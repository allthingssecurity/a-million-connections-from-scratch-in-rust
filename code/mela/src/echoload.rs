//! Chapter 12: Chetan's phones for any echo server, mela's or another
//! runtime's. Every phone speaks chapter 5's messages (a 4-byte length,
//! then the bytes): it sends Gudiya's announcement, 92 bytes on the wire,
//! and waits for the same 92 bytes back. An echo server in any language
//! sends back what it reads, so the same tool, with the same phones,
//! measures mela, Node and Python alike.
//!
//! One process, a few threads, each thread a loop of mela's own with its
//! share of the phones (chapter 11's way). The run has up to four parts:
//!
//! 1. **the calls**: every phone connects, sends one message and waits
//!    for it back; at most `pace` phones wait for their first answer at a
//!    time, the way a client's pool opens its lines. Timed from the first
//!    call to the last answer.
//! 2. **quiet**: nobody says anything for `quiet` seconds; then the
//!    server's resident memory is read again.
//! 3. **steady** (`every`): every phone sends one message every `every`
//!    ms, the turns spread evenly; a phone whose answer has not come by its
//!    next turn skips it and is counted late.
//! 4. **busy** (`busy`): that many phones send again as soon as their
//!    answer is back, as fast as the server answers.
//!
//! With `watch` (the server's process number), the tool reads the
//! server's memory, CPU time and threads, as `ps` would, between the
//! parts: `sys::memory::of_process`.

use crate::buffer::{InBuf, WriteQueue, frame};
use crate::echo::GUDIYA;
use crate::runtime::Loop;
use crate::sys::connect::connect_from;
use crate::sys::memory::{Process, of_process, resident_kib};
use std::cell::RefCell;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::rc::Rc;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Options {
    /// The server's ports; phone k calls `to[k % to.len()]`.
    pub to: Vec<SocketAddr>,
    pub phones: usize,
    /// Phone k calls from 127.1.0.(1 + k % from_ips) when not 0 (Linux).
    pub from_ips: usize,
    /// At most this many phones wait for their first answer at a time.
    pub pace: usize,
    pub quiet: f64,
    /// Steady: one message every `every` ms from every phone.
    pub every: Option<u64>,
    /// Busy: this many phones send again as soon as answered.
    pub busy: usize,
    /// How long each of the steady and busy parts lasts.
    pub secs: f64,
    pub threads: usize,
    /// The server's process number, to read its memory and CPU.
    pub watch: Option<u32>,
    /// Chapter 15: one part, the busy phones and the steady ones at once:
    /// the first `busy` phones of each thread send again as soon as they
    /// are answered, the others once every `every` ms.
    pub mixed: bool,
}

/// One timed part: what was sent and answered, and how long each took.
#[derive(Debug, Default)]
pub struct Part {
    pub sent: u64,
    pub answered: u64,
    pub late: u64,
    pub took_us: Vec<u32>,
    /// Chapter 15, mixed: what the busy phones sent and got back (their
    /// times are not in `took_us`, which is the steady phones' alone).
    pub busy_sent: u64,
    pub busy_answered: u64,
    /// The server, read as the part started and as it ended.
    pub server: Option<(Process, Process)>,
    pub secs: f64,
}

/// What the phones counted, all threads together.
#[derive(Debug, Default)]
pub struct Counted {
    pub connected: usize,
    pub refused: usize,
    pub first_error: Option<String>,
    pub answered_first: usize,
    /// From the first call to the last first answer.
    pub connect_secs: f64,
    pub wrong: u64,
    pub lost_lines: usize,
    /// The server before the first call, and after the quiet part.
    pub server_before: Option<Process>,
    pub server_quiet: Option<Process>,
    /// Chapter 16: the server as the quiet part began (its CPU while
    /// nobody spoke is the difference), and the tool's own memory.
    pub server_quiet_start: Option<Process>,
    pub tool_kib: u64,
    pub steady: Option<Part>,
    pub busy: Option<Part>,
    pub threads: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    /// The first message is out; not yet answered.
    Calling,
    Idle,
    Waiting(Instant),
    Gone,
}

struct Phone {
    line: TcpStream,
    fd: RawFd,
    inb: InBuf,
    out: WriteQueue,
    state: State,
}

/// One thread's phones and counts.
struct Tool {
    phones: Vec<Phone>,
    calling: usize,
    gone: usize,
    answered_first: usize,
    wrong: u64,
    /// Which part is running: its counts, and the phones that ask again.
    part: Part,
    busy: usize,
    sending: bool,
    mixed: bool,
}

type Shared = Rc<RefCell<Tool>>;

/// The message every phone sends: Gudiya's announcement with its length
/// in front, 4 + 88 = 92 bytes.
pub fn message() -> Vec<u8> {
    frame(GUDIYA.as_bytes())
}

/// Runs the phones; returns the count. The threads meet at a barrier
/// between the parts, with this thread, which reads the server.
pub fn run(opts: Options) -> io::Result<Counted> {
    let threads = opts.threads.clamp(1, opts.phones.max(1));
    let meet = Arc::new(Barrier::new(threads + 1));
    let read = |w: Option<u32>| w.and_then(|pid| of_process(pid).ok());
    let mut all = Counted {
        server_before: read(opts.watch),
        threads,
        ..Counted::default()
    };
    let t0 = Instant::now();
    let mut handles = Vec::new();
    for t in 0..threads {
        let mut o = opts.clone();
        o.phones = share_of(opts.phones, threads)(t);
        o.busy = share_of(opts.busy, threads)(t);
        o.pace = opts.pace.div_ceil(threads);
        let first = (0..t).map(share_of(opts.phones, threads)).sum();
        let m = Arc::clone(&meet);
        handles.push(thread::spawn(move || one_thread(o, first, t0, m)));
    }
    // 1. The calls; then 2. the quiet part.
    meet.wait();
    all.connect_secs = t0.elapsed().as_secs_f64();
    all.server_quiet_start = read(opts.watch);
    thread::sleep(Duration::from_secs_f64(opts.quiet));
    all.server_quiet = read(opts.watch);
    all.tool_kib = resident_kib().unwrap_or(0);
    meet.wait();
    // 3. and 4.: read the server as each part starts and ends. Mixed:
    // one part, the steady one, with the busy phones in it.
    let parts = [opts.every.is_some(), opts.busy > 0 && !opts.mixed];
    let mut timed = Vec::new();
    for on in parts {
        if !on {
            timed.push(None);
            continue;
        }
        meet.wait();
        let a = read(opts.watch);
        thread::sleep(Duration::from_secs_f64(opts.secs));
        timed.push(a.zip(read(opts.watch)));
        meet.wait();
    }
    let mut steady = Part::default();
    let mut busy = Part::default();
    for h in handles {
        let (c, s, b) = h
            .join()
            .map_err(|_| io::Error::other("a thread failed"))??;
        all.connected += c.connected;
        all.refused += c.refused;
        if all.first_error.is_none() {
            all.first_error = c.first_error;
        }
        all.answered_first += c.answered_first;
        all.wrong += c.wrong;
        all.lost_lines += c.lost_lines;
        add(&mut steady, s);
        add(&mut busy, b);
    }
    for (p, on, server, slot) in [
        (steady, parts[0], timed[0], &mut all.steady),
        (busy, parts[1], timed[1], &mut all.busy),
    ] {
        if on {
            *slot = Some(Part {
                server,
                secs: opts.secs,
                ..p
            });
        }
    }
    Ok(all)
}

/// How many phones thread t has (for the number of its first phone).
fn share_of(n: usize, threads: usize) -> impl Fn(usize) -> usize {
    move |t| n / threads + usize::from(t < n % threads)
}

fn add(all: &mut Part, p: Part) {
    all.sent += p.sent;
    all.answered += p.answered;
    all.late += p.late;
    all.took_us.extend(p.took_us);
    all.busy_sent += p.busy_sent;
    all.busy_answered += p.busy_answered;
}

/// One thread: its phones on its own loop, through every part.
fn one_thread(
    o: Options,
    first: usize,
    t0: Instant,
    meet: Arc<Barrier>,
) -> io::Result<(Counted, Part, Part)> {
    let mut lp = Loop::new(1, false)?;
    let msg = message();
    let tool = Rc::new(RefCell::new(Tool {
        phones: Vec::with_capacity(o.phones),
        calling: 0,
        gone: 0,
        answered_first: 0,
        wrong: 0,
        part: Part::default(),
        busy: 0,
        sending: false,
        mixed: o.mixed,
    }));
    let mut c = Counted::default();
    for k in 0..o.phones {
        while o.pace > 0 && tool.borrow().calling >= o.pace {
            lp.turn(true)?;
        }
        match call(&mut lp, &o, first + k, &msg) {
            Ok(p) => {
                let i = {
                    let mut tl = tool.borrow_mut();
                    tl.phones.push(p);
                    tl.calling += 1;
                    tl.phones.len() - 1
                };
                serve(&mut lp, &tool, i);
            }
            Err(e) => {
                c.refused += 1;
                c.first_error.get_or_insert(e.to_string());
            }
        }
    }
    // Every first answer, or at most 120 s since the first call.
    while tool.borrow().calling > 0 && t0.elapsed().as_secs() < 120 {
        lp.after(10, Box::new(|_| {}));
        lp.turn(true)?;
    }
    c.connected = tool.borrow().phones.len();
    meet.wait(); // the calls are done
    meet.wait(); // the quiet part is over (nothing to serve in it)
    let mut parts = Vec::new();
    let parts_on = if o.mixed {
        [(o.every.is_some(), o.busy), (false, 0)]
    } else {
        [(o.every.is_some(), 0), (o.busy > 0, o.busy)]
    };
    for (on, busy) in parts_on {
        if !on {
            parts.push(Part::default());
            continue;
        }
        {
            let mut tl = tool.borrow_mut();
            tl.part = Part::default();
            tl.busy = busy.min(tl.phones.len());
            tl.sending = true;
        }
        meet.wait();
        let every = if busy > 0 && !o.mixed { None } else { o.every };
        one_part(&mut lp, &tool, every, o.secs)?;
        parts.push(std::mem::take(&mut tool.borrow_mut().part));
        meet.wait();
    }
    let tl = tool.borrow();
    c.answered_first = tl.answered_first;
    c.wrong = tl.wrong;
    c.lost_lines = tl.gone;
    let busy = parts.pop().unwrap_or_default();
    let steady = parts.pop().unwrap_or_default();
    Ok((c, steady, busy))
}

/// One timed part: the steady turns or the busy phones, for `secs`; then
/// at most 5 s more for the answers still on their way.
fn one_part(
    lp: &mut Loop,
    tool: &Shared,
    every: Option<u64>,
    secs: f64,
) -> io::Result<()> {
    let n = tool.borrow().phones.len();
    let start = Instant::now();
    let busy = tool.borrow().busy;
    for k in 0..busy {
        ask(lp, tool, k);
    }
    let mut turns = 0u64;
    let end = start + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        if let (Some(ms), true) = (every, n > 0) {
            let ms_since = start.elapsed().as_secs_f64() * 1000.0;
            let due = (ms_since * n as f64 / ms as f64) as u64;
            while turns < due {
                let k = (turns % n as u64) as usize;
                turns += 1;
                if k < busy {
                    continue; // a busy phone sends when it is answered
                }
                let state = tool.borrow().phones[k].state;
                match state {
                    State::Waiting(_) => tool.borrow_mut().part.late += 1,
                    State::Idle => ask(lp, tool, k),
                    _ => {}
                }
            }
        }
        // Wake at least every ms, so the turns and the end come on time.
        lp.after(1, Box::new(|_| {}));
        lp.turn(true)?;
    }
    tool.borrow_mut().sending = false;
    let t = Instant::now();
    while waiting(tool) > 0 && t.elapsed() < Duration::from_secs(5) {
        lp.after(10, Box::new(|_| {}));
        lp.turn(true)?;
    }
    Ok(())
}

/// One phone: connect (from a 127.1.0.x address when asked), send the
/// first message, and hand the line to the loop.
fn call(lp: &mut Loop, o: &Options, k: usize, msg: &[u8]) -> io::Result<Phone> {
    let to = o.to[k % o.to.len()];
    let line = match (o.from_ips, to) {
        (0, _) => TcpStream::connect(to)?,
        (n, SocketAddr::V4(v4)) => {
            let from = Ipv4Addr::new(127, 1, 0, 1 + (k % n) as u8);
            connect_from(from, SocketAddrV4::new(*v4.ip(), v4.port()))?
        }
        (_, SocketAddr::V6(_)) => return Err(ErrorKind::Unsupported.into()),
    };
    let _ = line.set_nodelay(true);
    (&line).write_all(msg)?;
    line.set_nonblocking(true)?;
    let fd = line.as_raw_fd();
    lp.add(fd)?;
    Ok(Phone {
        line,
        fd,
        inb: InBuf::default(),
        out: WriteQueue::default(),
        state: State::Calling,
    })
}

fn waiting(tool: &Shared) -> usize {
    let tl = tool.borrow();
    tl.phones
        .iter()
        .filter(|p| matches!(p.state, State::Waiting(_)))
        .count()
}

/// Sends phone `k` the message again.
fn ask(lp: &mut Loop, tool: &Shared, k: usize) {
    if queue(tool, k) {
        serve(lp, tool, k);
    }
}

/// Queues the message for phone `k`, if it is idle and the tool is sending.
fn queue(tool: &Shared, k: usize) -> bool {
    let tl = &mut *tool.borrow_mut();
    if tl.phones[k].state != State::Idle || !tl.sending {
        return false;
    }
    if k < tl.busy && tl.mixed {
        tl.part.busy_sent += 1;
    } else {
        tl.part.sent += 1;
    }
    let p = &mut tl.phones[k];
    p.out.push(message());
    p.state = State::Waiting(Instant::now());
    true
}

/// Serves phone `k` until it has nothing more to do now. A busy phone whose
/// answer is already back asks again here, in a loop: a server on other
/// cores can answer before the tool reads (Netty, chapter 14), and calling
/// ask from serve each time grew the stack until it overflowed.
fn serve(lp: &mut Loop, tool: &Shared, k: usize) {
    while serve_once(lp, tool, k) && queue(tool, k) {}
}

/// Writes what phone `k` has queued and reads what came back, until the
/// kernel says "not now"; each whole message back is one answer. True when
/// a busy phone got its answer and should ask again.
fn serve_once(lp: &mut Loop, tool: &Shared, k: usize) -> bool {
    let mut again = false;
    {
        let tl = &mut *tool.borrow_mut();
        let p = &mut tl.phones[k];
        if p.state == State::Gone {
            return false;
        }
        let wrote = p.out.write_to(&mut p.line);
        let mut broken = wrote.is_err();
        if let Ok(w) = &wrote
            && w.not_now
        {
            let t2 = Rc::clone(tool);
            lp.when_writable(p.fd, Box::new(move |lp| serve(lp, &t2, k)));
        }
        let mut buf = [0u8; 4096];
        while !broken {
            match p.line.read(&mut buf) {
                Ok(0) => broken = true,
                Ok(n) => p.inb.push(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => broken = true,
            }
        }
        while let Ok(Some(body)) = tl.phones[k].inb.take_message() {
            if body != GUDIYA.as_bytes() {
                tl.wrong += 1;
            }
            match tl.phones[k].state {
                State::Calling => {
                    tl.calling -= 1;
                    tl.answered_first += 1;
                    tl.phones[k].state = State::Idle;
                }
                State::Waiting(sent) => {
                    let us = sent.elapsed().as_micros().min(u32::MAX as u128);
                    if k < tl.busy && tl.mixed {
                        tl.part.busy_answered += 1;
                    } else {
                        tl.part.took_us.push(us as u32);
                        tl.part.answered += 1;
                    }
                    tl.phones[k].state = State::Idle;
                    again = k < tl.busy;
                }
                _ => {}
            }
        }
        let p = &mut tl.phones[k];
        if broken {
            if p.state == State::Calling {
                tl.calling -= 1;
            }
            let p = &mut tl.phones[k];
            p.state = State::Gone;
            lp.forget(p.fd);
            let _ = p.line.shutdown(std::net::Shutdown::Both);
            tl.gone += 1;
            return false;
        }
        let t2 = Rc::clone(tool);
        lp.when_readable(p.fd, Box::new(move |lp| serve(lp, &t2, k)));
    }
    again
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gudiyas_message_is_92_bytes() {
        let m = message();
        assert_eq!(m.len(), 92);
        assert_eq!(&m[..4], &[0, 0, 0, 88]);
    }

    #[test]
    fn the_shares_add_up() {
        let f = share_of(10, 4);
        assert_eq!((0..4).map(f).collect::<Vec<_>>(), [3, 3, 2, 2]);
    }
}
