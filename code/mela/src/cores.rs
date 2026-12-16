//! Chapter 15: one loop on each core. `run` starts `loops` threads, each
//! with a loop of its own (chapter 8's `Loop`, its own kqueue or epoll and
//! its own back room), and gives every one of them a share of the phones,
//! in one of four ways:
//!
//! - **shared**: every loop watches the same listening sockets. A call
//!   lights the listener in every loop that waits, and all of them try to
//!   take it: one gets it, the others find nothing (the thundering herd);
//! - **exclusive**: the same, with Linux's EPOLLEXCLUSIVE, so that the
//!   kernel wakes one waiting loop for a call, not all of them;
//! - **reuseport**: each loop listens on the same ports with sockets of
//!   its own (SO_REUSEPORT), and the kernel puts each call in one of them;
//! - **hand**: loop 0 takes every call and hands each phone to the next
//!   loop in turn, through the lanes of `mailbox.rs` and chapter 7's line.
//!
//! Each loop then serves its phones alone, until they hang up: the loops
//! share no phone, no buffer and no lock.

use crate::echo::say;
use crate::mailbox::Mailbox;
use crate::runtime::Loop;
use crate::sys::connect::{listen_reuseport, waiting_room};
use crate::sys::cpu::thread_cpu;
use crate::sys::memory::resident_kib;
use std::cell::Cell;
use std::io::{self, ErrorKind};
use std::net::{SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

/// How the loops share the calls (`--accept`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accept {
    Shared,
    Exclusive,
    Reuseport,
    Hand,
}

impl Accept {
    pub fn parse(s: &str) -> Option<Accept> {
        match s {
            "shared" => Some(Accept::Shared),
            "exclusive" => Some(Accept::Exclusive),
            "reuseport" => Some(Accept::Reuseport),
            "hand" => Some(Accept::Hand),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Accept::Shared => "shared: every loop watches the same listener",
            Accept::Exclusive => {
                "exclusive: every loop watches the same listener, \
                 EPOLLEXCLUSIVE"
            }
            Accept::Reuseport => {
                "reuseport: a listener of its own in each loop"
            }
            Accept::Hand => "hand: loop 0 takes the calls and hands them on",
        }
    }

    /// The way mela uses unless told: SO_REUSEPORT on Linux, where the
    /// kernel spreads the calls; on the Mac, which gives every call to one
    /// of the listeners, loop 0 hands them on.
    pub fn best() -> Accept {
        if cfg!(target_os = "linux") {
            Accept::Reuseport
        } else {
            Accept::Hand
        }
    }
}

/// What is written in a lane: a phone handed to its loop, or a server's
/// own message.
pub enum Note<M> {
    Phone(TcpStream),
    Other(M),
}

/// One loop's counts, on a line of memory of its own (128 bytes apart), so
/// that one loop's writes never make another loop's core reload them.
#[repr(align(128))]
#[derive(Default)]
pub struct Slot {
    /// Calls this loop took from a listener (handed on or kept).
    pub accepted: AtomicU64,
    /// Phones this loop serves (handed to it, or kept).
    pub phones: AtomicU64,
    /// Times a listener was lit in this loop, and of those, the times the
    /// first accept found no call (another loop had taken it).
    pub lit: AtomicU64,
    pub empty: AtomicU64,
    /// Answers sent, and phones on the line now (from the server).
    pub answered: AtomicU64,
    pub on_line: AtomicU64,
    /// This loop's thread's CPU time, in µs.
    pub cpu_us: AtomicU64,
}

/// Every loop's counts.
pub struct Counts {
    pub slots: Vec<Slot>,
}

/// How a loop's server is set up, and what the loops share.
#[derive(Clone)]
pub struct Plan {
    pub loops: usize,
    pub accept: Accept,
    pub ports: Vec<SocketAddrV4>,
    /// Back-room workers in each loop.
    pub workers: usize,
    /// Print every loop's counts once a second.
    pub report: bool,
}

/// How a loop's server takes a phone it is given.
pub type Welcome = Rc<dyn Fn(&mut Loop, TcpStream)>;

/// What a loop's server does with a message from another loop.
pub type OnNote<M> = Rc<dyn Fn(&mut Loop, M)>;

/// What a loop's server gives back from its setup: how it takes a phone,
/// what it does with a message from another loop, and its counts for the
/// report (phones on the line, answers so far).
pub struct Server<M> {
    pub welcome: Welcome,
    pub note: OnNote<M>,
    pub counts: Rc<dyn Fn() -> (u64, u64)>,
}

/// One loop's place: its number, the lanes and the counts.
pub struct Here<M> {
    pub me: usize,
    pub mail: Arc<Mailbox<Note<M>>>,
    pub counts: Arc<Counts>,
}

impl<M> Clone for Here<M> {
    fn clone(&self) -> Here<M> {
        Here {
            me: self.me,
            mail: Arc::clone(&self.mail),
            counts: Arc::clone(&self.counts),
        }
    }
}

/// Starts `plan.loops` loops, each set up by `setup` on its own thread,
/// and serves until the program stops. This thread prints the report.
pub fn run<M, F>(plan: Plan, setup: F) -> io::Result<()>
where
    M: Send + 'static,
    F: Fn(&mut Loop, &Here<M>) -> io::Result<Server<M>> + Send + Sync,
    F: 'static,
{
    let n = plan.loops.max(1);
    if plan.accept == Accept::Exclusive && cfg!(not(target_os = "linux")) {
        return Err(io::Error::new(
            ErrorKind::Unsupported,
            "EPOLLEXCLUSIVE is Linux's; the Mac's kqueue has no such flag",
        ));
    }
    // The shared ways open the listeners once, here; reuseport opens one
    // set in each loop.
    let shared = match plan.accept {
        Accept::Reuseport => Vec::new(),
        _ => plan
            .ports
            .iter()
            .map(|a| {
                let l = TcpListener::bind(a)?;
                waiting_room(&l, 65535)?;
                l.set_nonblocking(true)?;
                Ok(l)
            })
            .collect::<io::Result<Vec<_>>>()?,
    };
    let shared = Arc::new(shared);
    let mail = Mailbox::<Note<M>>::new(n);
    let counts = Arc::new(Counts {
        slots: (0..n).map(|_| Slot::default()).collect(),
    });
    let ready = Arc::new(Barrier::new(n + 1));
    let setup = Arc::new(setup);
    let mut threads = Vec::new();
    for me in 0..n {
        let here = Here {
            me,
            mail: Arc::clone(&mail),
            counts: Arc::clone(&counts),
        };
        let (plan, shared) = (plan.clone(), Arc::clone(&shared));
        let (ready, setup) = (Arc::clone(&ready), Arc::clone(&setup));
        threads.push(
            thread::Builder::new()
                .name(format!("loop {me}"))
                .spawn(move || one_loop(plan, here, shared, ready, &*setup))?,
        );
    }
    ready.wait();
    if plan.report {
        report_every_second(&counts, n, &threads);
    }
    for t in threads {
        t.join()
            .map_err(|_| io::Error::other("a loop's thread failed"))??;
    }
    Ok(())
}

fn one_loop<M, F>(
    plan: Plan,
    here: Here<M>,
    shared: Arc<Vec<TcpListener>>,
    ready: Arc<Barrier>,
    setup: &F,
) -> io::Result<()>
where
    M: Send + 'static,
    F: Fn(&mut Loop, &Here<M>) -> io::Result<Server<M>>,
{
    let mut lp = Loop::new(plan.workers, false)?;
    here.mail.join(here.me, lp.wake_up());
    let server = match setup(&mut lp, &here) {
        Ok(s) => s,
        Err(e) => {
            ready.wait();
            return Err(e);
        }
    };
    // Every loop is ready before any call is taken, so that a phone
    // handed on finds its loop listening for the lane.
    ready.wait();
    let me = here.me;
    let (mail, welcome) = (Arc::clone(&here.mail), Rc::clone(&server.welcome));
    let note = Rc::clone(&server.note);
    let h2 = here.clone();
    let mut got = Vec::new();
    lp.when_woken(Box::new(move |lp| {
        mail.take(me, &mut got);
        for n in got.drain(..) {
            match n {
                Note::Phone(line) => {
                    h2.counts.slots[me].phones.fetch_add(1, Relaxed);
                    welcome(lp, line)
                }
                Note::Other(m) => note(lp, m),
            }
        }
    }));
    let next = Rc::new(Cell::new(me));
    let mine = match plan.accept {
        Accept::Reuseport => plan
            .ports
            .iter()
            .map(|a| {
                let l = listen_reuseport(*a, 65535)?;
                l.set_nonblocking(true)?;
                Ok(Rc::new(l))
            })
            .collect::<io::Result<Vec<_>>>()?,
        Accept::Hand if me != 0 => Vec::new(),
        _ => shared
            .iter()
            .map(|l| l.try_clone().map(Rc::new))
            .collect::<io::Result<Vec<_>>>()?,
    };
    for l in mine {
        let fd = l.as_raw_fd();
        match plan.accept {
            #[cfg(target_os = "linux")]
            Accept::Exclusive => lp.add_listener_exclusive(fd)?,
            _ => lp.add_listener(fd)?,
        }
        let take = Taker {
            here: here.clone(),
            accept: plan.accept,
            welcome: Rc::clone(&server.welcome),
            next: Rc::clone(&next),
        };
        take.calls(&mut lp, l, false);
    }
    every_second(&mut lp, here, server.counts);
    lp.run()
}

/// A loop's way of taking calls from one listener.
struct Taker<M> {
    here: Here<M>,
    accept: Accept,
    welcome: Welcome,
    /// Hand: the loop the next phone goes to.
    next: Rc<Cell<usize>>,
}

impl<M: Send + 'static> Taker<M> {
    /// The listener is lit (`lit`), or this is the first look: take every
    /// call waiting, then ask to be called again.
    fn calls(self, lp: &mut Loop, l: Rc<TcpListener>, lit: bool) {
        let slot = &self.here.counts.slots[self.here.me];
        if lit {
            slot.lit.fetch_add(1, Relaxed);
        }
        let mut took = 0;
        loop {
            match l.accept() {
                Ok((line, _)) => {
                    took += 1;
                    slot.accepted.fetch_add(1, Relaxed);
                    self.place(lp, line);
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => {
                    say(&format!("loop {}: accept: {e}", self.here.me));
                    break;
                }
            }
        }
        if lit && took == 0 {
            slot.empty.fetch_add(1, Relaxed);
        }
        let fd = l.as_raw_fd();
        lp.when_readable(fd, Box::new(move |lp| self.calls(lp, l, true)));
    }

    /// Keeps the phone, or (hand) sends it to the next loop in turn.
    fn place(&self, lp: &mut Loop, line: TcpStream) {
        let (me, n) = (self.here.me, self.here.mail.loops());
        let to = if self.accept == Accept::Hand {
            let k = self.next.get();
            self.next.set((k + 1) % n);
            k
        } else {
            me
        };
        if to == me {
            self.here.counts.slots[me].phones.fetch_add(1, Relaxed);
            return (self.welcome)(lp, line);
        }
        if let Err(e) = self.here.mail.send(me, to, Note::Phone(line)) {
            say(&format!("loop {me}: handing a phone to loop {to}: {e}"));
        }
    }
}

/// A listener only this loop watches (a shard's own port): every call on
/// it is this loop's.
pub fn listen_here<M: Send + 'static>(
    lp: &mut Loop,
    here: &Here<M>,
    l: TcpListener,
    welcome: Welcome,
) -> io::Result<()> {
    waiting_room(&l, 65535)?;
    l.set_nonblocking(true)?;
    lp.add_listener(l.as_raw_fd())?;
    let take = Taker {
        here: here.clone(),
        accept: Accept::Reuseport,
        welcome,
        next: Rc::new(Cell::new(here.me)),
    };
    take.calls(lp, Rc::new(l), false);
    Ok(())
}

/// Once a second, each loop writes its own counts and CPU time where the
/// report can read them.
fn every_second<M: Send + 'static>(
    lp: &mut Loop,
    here: Here<M>,
    counts: Rc<dyn Fn() -> (u64, u64)>,
) {
    let slot = &here.counts.slots[here.me];
    let (on_line, answered) = counts();
    slot.on_line.store(on_line, Relaxed);
    slot.answered.store(answered, Relaxed);
    let cpu = thread_cpu().unwrap_or_default().as_micros() as u64;
    slot.cpu_us.store(cpu, Relaxed);
    lp.after(1000, Box::new(move |lp| every_second(lp, here, counts)));
}

/// The report: one line a second, when anything moved, with each loop's
/// numbers in loop order.
fn report_every_second(
    c: &Counts,
    n: usize,
    threads: &[thread::JoinHandle<io::Result<()>>],
) {
    let read = |f: &dyn Fn(&Slot) -> u64| -> Vec<u64> {
        c.slots.iter().map(f).collect()
    };
    let mut last = (Instant::now(), read(&|s| s.cpu_us.load(Relaxed)));
    let mut said = Vec::new();
    while !threads.iter().any(|t| t.is_finished()) {
        thread::sleep(Duration::from_secs(1));
        let now = Instant::now();
        let cpu = read(&|s| s.cpu_us.load(Relaxed));
        let secs = now.duration_since(last.0).as_secs_f64().max(1e-9);
        let share: Vec<String> = cpu
            .iter()
            .zip(&last.1)
            .map(|(a, b)| {
                let us = a.saturating_sub(*b) as f64;
                format!("{:.0}%", us / 1e4 / secs)
            })
            .collect();
        last = (now, cpu);
        let nums = [
            read(&|s| s.on_line.load(Relaxed)),
            read(&|s| s.phones.load(Relaxed)),
            read(&|s| s.accepted.load(Relaxed)),
            read(&|s| s.lit.load(Relaxed)),
            read(&|s| s.empty.load(Relaxed)),
            read(&|s| s.answered.load(Relaxed)),
        ];
        let busy = share.iter().any(|s| s != "0%");
        if nums.to_vec() == said && !busy {
            continue;
        }
        said = nums.to_vec();
        let list = |v: &Vec<u64>| {
            v.iter().map(u64::to_string).collect::<Vec<_>>().join(" ")
        };
        say(&format!(
            "{n} loops: on the line [{}]; phones given [{}]; calls taken \
             [{}]; listener lit [{}], found nothing [{}]; answers [{}]; CPU \
             [{}]; resident {} KiB",
            list(&nums[0]),
            list(&nums[1]),
            list(&nums[2]),
            list(&nums[3]),
            list(&nums[4]),
            list(&nums[5]),
            share.join(" "),
            resident_kib().unwrap_or(0)
        ));
    }
}
