//! Chapter 8: mela's loop as a library. One `Loop`, over kqueue on the Mac
//! and epoll on Linux (whichever the machine has, chosen when mela is
//! compiled, in `poller.rs`), with chapter 6's timers and chapter 7's back
//! room behind it. A program hands the loop callbacks: functions the loop
//! calls, once, when what they wait for has happened. Not one line of this
//! file names a kernel.
//!
//! Every line is put on the kernel's list once, for reading and writing,
//! edge-triggered, as mio does. So the rule for a callback is chapter 4's:
//! read (or write) until the kernel says "not now", and only then ask the
//! loop to call you back.

use crate::buffer::InBuf;
use crate::echo::say;
use crate::poller::{KERNEL, Poller};
use crate::pool::{Done, Job, Outcome, Pool, Tag, Workers};
use crate::timer::{Clock, Kind, Ms, Timers};
use crate::waker::{How, WakeUp};
use std::io::{self, ErrorKind, Read};
use std::net::TcpStream;
use std::os::fd::RawFd;
use std::sync::Arc;

/// What the loop calls, once, with the loop itself, so that it can ask
/// for the next thing.
pub type Callback = Box<dyn FnOnce(&mut Loop)>;

/// What the loop calls when a back-room job is done, with its outcome.
pub type AfterJob = Box<dyn FnOnce(&mut Loop, Outcome)>;

/// Chapter 15: what the loop calls on every wake-up from another thread,
/// for as long as the loop runs (the messages from the other loops).
pub type OnWake = Box<dyn FnMut(&mut Loop)>;

/// The two callbacks a line can be waiting with.
#[derive(Default)]
struct Line {
    on_read: Option<Callback>,
    on_write: Option<Callback>,
    /// Chapter 15: the lamp lit while nobody waited to read.
    missed: bool,
}

/// Things kept by number, with the numbers of empty places reused.
struct Slots<T> {
    all: Vec<Option<T>>,
    free: Vec<usize>,
}

impl<T> Slots<T> {
    fn new() -> Slots<T> {
        Slots {
            all: Vec::new(),
            free: Vec::new(),
        }
    }

    fn put(&mut self, t: T) -> usize {
        match self.free.pop() {
            Some(k) => {
                self.all[k] = Some(t);
                k
            }
            None => {
                self.all.push(Some(t));
                self.all.len() - 1
            }
        }
    }

    fn take(&mut self, k: usize) -> Option<T> {
        let t = self.all.get_mut(k)?.take();
        if t.is_some() {
            self.free.push(k);
        }
        t
    }
}

/// What the loop has done, for `--show` and the report.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counts {
    pub wakeups: u64,
    pub callbacks: u64,
}

/// mela's loop: the kernel's list, the timers and the back room.
pub struct Loop {
    poller: Poller,
    /// Each line's waiting callbacks, by file descriptor.
    lines: Vec<Line>,
    clock: Clock,
    timers: Box<dyn Timers>,
    /// The callback each timer calls, by the number the timer carries.
    alarms: Slots<Callback>,
    pool: Pool,
    wake: Arc<WakeUp>,
    /// The callback each back-room job calls, by the job's number.
    after: Slots<AfterJob>,
    /// Callbacks to call on this turn, in the order they became due.
    due: Vec<Callback>,
    /// Chapter 15: called on every wake-up from another thread.
    on_wake: Vec<OnWake>,
    fired: Vec<u64>,
    done: Vec<Done>,
    /// One buffer for every read: a phone's bytes are moved into its own
    /// input buffer at once.
    scratch: Vec<u8>,
    counts: Counts,
    show: bool,
}

/// The most one read takes: the size of the loop's one buffer. A read
/// that returns less found the line empty for that moment (chapter 15).
pub const READ_BYTES: usize = 64 * 1024;

impl Loop {
    /// A loop with a back room of `workers` threads.
    pub fn new(workers: usize, show: bool) -> io::Result<Loop> {
        let mut poller = Poller::new(1024)?;
        let wake = Arc::new(WakeUp::new(&mut poller, How::best())?);
        let pool = Pool::new(Workers::Fixed(workers), Arc::clone(&wake), false);
        Ok(Loop {
            poller,
            lines: Vec::new(),
            clock: Clock::start(),
            timers: Kind::Heap.make(),
            alarms: Slots::new(),
            pool,
            wake,
            after: Slots::new(),
            due: Vec::new(),
            on_wake: Vec::new(),
            fired: Vec::new(),
            done: Vec::new(),
            scratch: vec![0; READ_BYTES],
            counts: Counts::default(),
            show,
        })
    }

    /// The kernel's call underneath: "kqueue" or "epoll".
    pub fn kernel(&self) -> &'static str {
        KERNEL
    }

    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// The loop's clock, in milliseconds since it started.
    pub fn now(&self) -> f64 {
        self.clock.now_f()
    }

    /// Puts a line on the kernel's list, for reading and writing, once.
    pub fn add(&mut self, fd: RawFd) -> io::Result<()> {
        self.poller.watch_both(fd)?;
        let at = fd as usize;
        if self.lines.len() <= at {
            self.lines.resize_with(at + 1, Line::default);
        }
        Ok(())
    }

    /// Puts a listening socket on the list, for calls coming in.
    pub fn add_listener(&mut self, fd: RawFd) -> io::Result<()> {
        self.poller.watch(fd, crate::poller::Trigger::Edge)?;
        let at = fd as usize;
        if self.lines.len() <= at {
            self.lines.resize_with(at + 1, Line::default);
        }
        Ok(())
    }

    /// Chapter 15: puts a listening socket that other loops watch too on
    /// this loop's list, so that the kernel wakes only one of the loops
    /// that wait for a call (epoll's EPOLLEXCLUSIVE, Linux 4.5 and later).
    #[cfg(target_os = "linux")]
    pub fn add_listener_exclusive(&mut self, fd: RawFd) -> io::Result<()> {
        self.poller.watch_exclusive(fd)?;
        let at = fd as usize;
        if self.lines.len() <= at {
            self.lines.resize_with(at + 1, Line::default);
        }
        Ok(())
    }

    /// Chapter 15: calls `f` on every wake-up from another thread, after
    /// the back room's finished jobs, for as long as the loop runs.
    pub fn when_woken(&mut self, f: OnWake) {
        self.on_wake.push(f);
    }

    /// Forgets a line's callbacks, before its socket is closed (the kernel
    /// takes a closed socket off its list by itself).
    pub fn forget(&mut self, fd: RawFd) {
        if let Some(line) = self.lines.get_mut(fd as usize) {
            *line = Line::default();
        }
    }

    /// Calls `f` once, the next time `fd` has something to read. Ask only
    /// after a read said "not now".
    pub fn when_readable(&mut self, fd: RawFd, f: Callback) {
        let line = &mut self.lines[fd as usize];
        line.missed = false;
        line.on_read = Some(f);
    }

    /// Chapter 15: like `when_readable`, for a phone whose last read was
    /// short and that has not read since: if the lamp lit in between, while
    /// nobody waited, `f` is due on this turn; otherwise on the next lamp.
    pub fn when_new_bytes(&mut self, fd: RawFd, f: Callback) {
        let line = &mut self.lines[fd as usize];
        if std::mem::take(&mut line.missed) {
            self.due.push(f);
        } else {
            line.on_read = Some(f);
        }
    }

    /// Calls `f` once, the next time the kernel has room on `fd` again.
    /// Ask only after a write said "not now".
    pub fn when_writable(&mut self, fd: RawFd, f: Callback) {
        self.lines[fd as usize].on_write = Some(f);
    }

    /// Calls `f` once, `ms` milliseconds from now.
    pub fn after(&mut self, ms: Ms, f: Callback) {
        let what = self.alarms.put(f) as u64;
        self.timers.add(self.clock.now() + ms, what);
    }

    /// Calls `f` on the next turn, which will not sleep: a way to go on
    /// later without calling yourself again and again, and without making
    /// every other line wait while you do.
    /// How many turns the loop has made (chapter 17: one question a
    /// phone a turn).
    pub fn turns(&self) -> u64 {
        self.counts.wakeups
    }

    pub fn soon(&mut self, f: Callback) {
        self.due.push(f);
    }

    /// The line the back room uses to wake the loop (chapter 7), for a
    /// thread that is not the loop's.
    pub fn wake_up(&self) -> Arc<WakeUp> {
        Arc::clone(&self.wake)
    }

    /// Hands `work` to the back room; calls `then` with its outcome, on
    /// the loop's thread, once a worker has done it.
    pub fn back_room(
        &mut self,
        work: Box<dyn FnOnce() -> Outcome + Send>,
        then: AfterJob,
    ) -> io::Result<()> {
        let seq = self.after.put(then) as u64;
        self.pool.submit(Job {
            tag: Tag { phone: 0, seq },
            work,
        })
    }

    /// Reads what `line` has into `inb`, through the loop's one buffer.
    /// Ok(0): the phone hung up. "Not now" comes back as an error.
    pub fn read(
        &mut self,
        line: &mut TcpStream,
        inb: &mut InBuf,
    ) -> io::Result<usize> {
        loop {
            match line.read(&mut self.scratch) {
                Ok(n) => {
                    inb.push(&self.scratch[..n]);
                    return Ok(n);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }

    /// One turn: wait for the kernel (or not, if `sleep` is false), then
    /// call every callback that has become due: lit lines, timers and
    /// finished jobs.
    pub fn turn(&mut self, sleep: bool) -> io::Result<()> {
        let timeout = if sleep && self.due.is_empty() {
            self.clock.timeout(self.timers.next_due())
        } else {
            0
        };
        let slept = self.clock.now_f();
        // A signal, or strace attaching, cuts the wait short (EINTR): a
        // turn with nothing lit, not an error. (Chapter 12 found it.)
        let n = match self.poller.wait(timeout) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => 0,
            Err(e) => return Err(e),
        };
        self.counts.wakeups += 1;
        if self.show && n > 0 {
            self.say_lit(n, self.clock.now_f() - slept);
        }
        let mut jobs = false;
        for i in 0..n {
            let lit = self.poller.lit(i);
            if lit.wake {
                jobs = true;
                continue;
            }
            let line = &mut self.lines[lit.fd as usize];
            if lit.read {
                match line.on_read.take() {
                    Some(f) => self.due.push(f),
                    None => line.missed = true,
                }
            }
            if lit.write {
                self.due.extend(line.on_write.take());
            }
        }
        self.fire_timers();
        if jobs {
            self.wake.clear()?;
            self.back_from_the_room();
            self.woken();
        }
        self.call_due();
        Ok(())
    }

    /// Runs turn after turn, as long as the program has a line to serve.
    pub fn run(&mut self) -> io::Result<()> {
        loop {
            self.turn(true)?;
        }
    }

    /// For `--show`: what the kernel handed back, and how long we slept.
    fn say_lit(&self, n: usize, slept: f64) {
        let what: Vec<String> = (0..n)
            .map(|i| self.poller.lit(i))
            .map(|lit| match (lit.wake, lit.read, lit.write) {
                (true, _, _) => "the back room's line".to_string(),
                (_, true, true) => format!("fd {} (read, write)", lit.fd),
                (_, true, _) => format!("fd {} (read)", lit.fd),
                _ => format!("fd {} (write)", lit.fd),
            })
            .collect();
        say(&format!(
            "loop: wake-up {}, after {slept:.3} ms in {KERNEL}: {} lit",
            self.counts.wakeups,
            what.join(", ")
        ));
    }

    fn fire_timers(&mut self) {
        self.timers.fire(self.clock.now(), &mut self.fired);
        for what in self.fired.drain(..) {
            self.due.extend(self.alarms.take(what as usize));
        }
    }

    /// Every finished job's callback, with its outcome, called at once.
    fn back_from_the_room(&mut self) {
        self.pool.take_done(&mut self.done);
        for d in std::mem::take(&mut self.done) {
            if let Some(then) = self.after.take(d.tag.seq as usize) {
                if self.show {
                    let ms = d.took.as_secs_f64() * 1000.0;
                    say(&format!(
                        "loop: a job back from worker {} ({ms:.3} ms); \
                         calling its callback",
                        d.worker
                    ));
                }
                self.counts.callbacks += 1;
                then(self, d.outcome);
            }
        }
    }

    /// Chapter 15: the callbacks that want every wake-up. One may add
    /// another while it runs; both stay.
    fn woken(&mut self) {
        let mut all = std::mem::take(&mut self.on_wake);
        for f in &mut all {
            f(self);
        }
        all.append(&mut self.on_wake);
        self.on_wake = all;
    }

    /// Calls the due callbacks in order. One that asks for `soon` waits
    /// for the next turn, behind the lines lit by then.
    fn call_due(&mut self) {
        if self.show && !self.due.is_empty() {
            let n = self.due.len();
            let s = if n == 1 { "" } else { "s" };
            say(&format!("loop: {n} callback{s} due; calling them"));
        }
        for f in std::mem::take(&mut self.due) {
            self.counts.callbacks += 1;
            f(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::rc::Rc;
    use std::time::Instant;

    #[test]
    fn a_timer_calls_back_once() {
        let mut lp = Loop::new(1, false).unwrap();
        let rang = Rc::new(Cell::new(0));
        let r = Rc::clone(&rang);
        let t = Instant::now();
        lp.after(30, Box::new(move |_| r.set(r.get() + 1)));
        while rang.get() == 0 {
            lp.turn(true).unwrap();
        }
        assert!(t.elapsed().as_millis() >= 30);
        lp.turn(false).unwrap();
        assert_eq!(rang.get(), 1);
    }

    #[test]
    fn a_job_comes_back_on_the_loop() {
        let mut lp = Loop::new(2, false).unwrap();
        let got = Rc::new(Cell::new(0));
        let g = Rc::clone(&got);
        let work = Box::new(|| Ok(vec![7u8; 3]));
        let then: AfterJob =
            Box::new(move |_, out: Outcome| g.set(out.unwrap().len()));
        lp.back_room(work, then).unwrap();
        while got.get() == 0 {
            lp.turn(true).unwrap();
        }
        assert_eq!(got.get(), 3);
    }
}
