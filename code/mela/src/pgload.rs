//! Chapter 11: Chetan's phones that speak PostgreSQL's protocol. One
//! process and one thread, on mela's own loop (kqueue on the Mac, epoll on
//! Linux), so that ten thousand or a hundred thousand phones cost the tool
//! one thread, not one each. Each phone connects, sends the startup
//! message, waits for ReadyForQuery, and then:
//!
//! - **steady** (`every`): every phone sends one query every so many ms,
//!   the phones' turns spread evenly over that time; a phone whose last
//!   reply has not come when its turn comes is counted late and skips it;
//! - **busy** (`busy`): that many phones send the next query as soon as
//!   the last reply is back, as fast as the server answers.
//!
//! Each query is an INSERT of a notice under a new id, or a point SELECT
//! of an id this run inserted, chosen at random by `reads_percent`.

use crate::buffer::{InBuf, WriteQueue};
use crate::echo::GUDIYA;
use crate::pgwire;
use crate::runtime::Loop;
use crate::sys::connect::connect_from;
use crate::sys::cpu::thread_cpu;
use crate::sys::memory::resident_kib;
use crate::timer::Dice;
use std::cell::RefCell;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::rc::Rc;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::{Duration, Instant};

/// The notice every INSERT carries: Gudiya's, without its newline, 87
/// bytes.
pub fn notice() -> &'static str {
    GUDIYA.trim_end()
}

#[derive(Clone, Debug)]
pub struct Options {
    /// The server's ports; phone k calls `to[k % to.len()]`.
    pub to: Vec<SocketAddr>,
    pub phones: usize,
    /// Steady: one query every `every` ms from every phone.
    pub every: Option<u64>,
    /// Busy: this many phones ask again as soon as the reply is back.
    pub busy: usize,
    pub reads_percent: u64,
    pub secs: f64,
    /// The first id this run inserts (runs that follow each other keep
    /// their ids apart).
    pub first_id: i64,
    /// Inserts only, and keep every id whose INSERT was answered.
    pub keep_acked: bool,
    /// At most this many startups unanswered at a time (0: no limit).
    pub pace: usize,
    /// Threads, each with its own loop and its share of the phones.
    pub threads: usize,
    /// Chapter 15: (shards, port): phone k calls shard k mod shards on
    /// `port + k mod shards`, and asks only for ids that shard owns.
    pub shard_aware: Option<(usize, u16)>,
    /// Chapter 16: phone k of each thread calls from 127.1.0.(1 + k %
    /// from_ips) when not 0 (Linux), so that a million phones do not run
    /// out of ports for their own end.
    pub from_ips: usize,
    /// Chapter 16: with `busy`, the first `warm` seconds are not counted in
    /// the window (`window_*` below), so that the window sees the phones
    /// only once each has asked again many times.
    pub warm: f64,
}

#[derive(Clone, Copy, PartialEq)]
enum State {
    Starting,
    Idle,
    /// A query is out: when it was sent, and the id if an INSERT.
    Waiting(Instant, Option<i64>),
    Gone,
}

struct Phone {
    line: TcpStream,
    fd: RawFd,
    inb: InBuf,
    out: WriteQueue,
    state: State,
    failed: bool,
}

/// What the phones counted.
#[derive(Debug, Default)]
pub struct Counted {
    pub connected: usize,
    pub refused: usize,
    pub first_error: Option<String>,
    /// Connected and answered startup (or gone), from the first call.
    pub connect_secs: f64,
    pub ready: usize,
    pub sent: u64,
    pub inserts: u64,
    pub reads: u64,
    pub answered: u64,
    pub errors: u64,
    pub late: u64,
    pub lost_lines: usize,
    /// Each answered query's time, in µs, sent to ReadyForQuery: all,
    /// then the inserts and the reads apart.
    pub took_us: Vec<u32>,
    /// Chapter 16: the answers that came from `warm` seconds after the
    /// start to the end of the run, their times, and the window's length.
    pub window_answered: u64,
    pub window_us: Vec<u32>,
    pub window_secs: f64,
    pub insert_us: Vec<u32>,
    pub read_us: Vec<u32>,
    pub acked: Vec<i64>,
    /// The tool's own CPU while the queries ran, and its memory.
    pub cpu_secs: f64,
    pub run_secs: f64,
    pub resident_kib: u64,
    pub threads: usize,
}

struct Tool {
    opts: Options,
    phones: Vec<Phone>,
    counted: Counted,
    dice: Dice,
    /// For each shard (one, unless shard-aware): the next id to insert,
    /// and the ids inserted so far.
    next_id: Vec<i64>,
    inserted: Vec<Vec<i64>>,
    stop_sending: bool,
    /// Chapter 16: answers from this moment on are in the window.
    window_from: Option<Instant>,
    /// Phones waiting for their startup's answer, and phones gone.
    starting: usize,
    gone: usize,
}

type Shared = Rc<RefCell<Tool>>;

/// Runs the phones; returns the count. With `threads` above 1, the
/// phones are shared out among that many threads, each with a loop of its
/// own, in this one process; each thread's ids start 100,000,000 apart.
pub fn run(opts: Options) -> io::Result<Counted> {
    let threads = opts.threads.clamp(1, opts.phones.max(1));
    let all_ready = Arc::new(Barrier::new(threads));
    if threads == 1 {
        return run_one(opts, all_ready);
    }
    let mut handles = Vec::new();
    for t in 0..threads {
        let mut o = opts.clone();
        o.phones =
            opts.phones / threads + usize::from(t < opts.phones % threads);
        o.busy = opts.busy / threads + usize::from(t < opts.busy % threads);
        o.pace = opts.pace.div_ceil(threads);
        o.first_id = opts.first_id + 100_000_000 * t as i64;
        let b = Arc::clone(&all_ready);
        handles.push(thread::spawn(move || run_one(o, b)));
    }
    let mut all = Counted::default();
    for h in handles {
        let c = h
            .join()
            .map_err(|_| io::Error::other("a thread failed"))??;
        all.connected += c.connected;
        all.refused += c.refused;
        if all.first_error.is_none() {
            all.first_error = c.first_error;
        }
        all.connect_secs = all.connect_secs.max(c.connect_secs);
        all.ready += c.ready;
        all.sent += c.sent;
        all.inserts += c.inserts;
        all.reads += c.reads;
        all.answered += c.answered;
        all.errors += c.errors;
        all.late += c.late;
        all.lost_lines += c.lost_lines;
        all.took_us.extend(c.took_us);
        all.window_answered += c.window_answered;
        all.window_us.extend(c.window_us);
        all.window_secs = all.window_secs.max(c.window_secs);
        all.insert_us.extend(c.insert_us);
        all.read_us.extend(c.read_us);
        all.acked.extend(c.acked);
        all.cpu_secs += c.cpu_secs;
        all.run_secs = all.run_secs.max(c.run_secs);
    }
    all.threads = threads;
    all.resident_kib = resident_kib().unwrap_or(0);
    Ok(all)
}

fn run_one(opts: Options, all_ready: Arc<Barrier>) -> io::Result<Counted> {
    let mut lp = Loop::new(1, false)?;
    let hello = pgwire::startup("khoya", "desk");
    let (n, pace, to) = (opts.phones, opts.pace, opts.to.clone());
    let first_id = opts.first_id;
    let shards = opts.shard_aware.map_or(1, |(s, _)| s.max(1));
    let tool = Rc::new(RefCell::new(Tool {
        opts,
        phones: Vec::with_capacity(n),
        counted: Counted::default(),
        dice: Dice::new(7),
        // Shard s's ids: the first at or after first_id that s owns, then
        // every `shards`th.
        next_id: (0..shards)
            .map(|s| {
                let off = (s as i64 - first_id).rem_euclid(shards as i64);
                first_id + off
            })
            .collect(),
        inserted: vec![Vec::new(); shards],
        stop_sending: false,
        window_from: None,
        starting: 0,
        gone: 0,
    }));
    let t = Instant::now();
    for k in 0..n {
        // With a pace, at most that many phones wait for their startup's
        // answer at a time, as a client's pool of connections opens them.
        while pace > 0 && starting(&tool) >= pace {
            lp.turn(true)?;
        }
        let to = match tool.borrow().opts.shard_aware {
            Some((s, port)) => {
                let p = port.saturating_add((k % s.max(1)) as u16);
                SocketAddr::from(([127, 0, 0, 1], p))
            }
            None => to[k % to.len()],
        };
        let from = match tool.borrow().opts.from_ips {
            0 => None,
            ips => Some(Ipv4Addr::new(127, 1, 0, 1 + (k % ips) as u8)),
        };
        match call(&mut lp, from, to, &hello) {
            Ok(p) => {
                let i = {
                    let mut tl = tool.borrow_mut();
                    tl.phones.push(p);
                    tl.starting += 1;
                    tl.phones.len() - 1
                };
                serve(&mut lp, &tool, i);
            }
            Err(e) => {
                let mut tl = tool.borrow_mut();
                tl.counted.refused += 1;
                tl.counted.first_error.get_or_insert(e.to_string());
            }
        }
    }
    let n = tool.borrow().phones.len();
    if n == 0 {
        let e = tool.borrow_mut().counted.first_error.take();
        return Err(io::Error::other(format!(
            "no phone connected: {}",
            e.unwrap_or_default()
        )));
    }
    // Wait for every phone's ReadyForQuery (at most 120 s).
    while tool.borrow().counted.ready + gone(&tool) < n
        && t.elapsed() < Duration::from_secs(120)
    {
        lp.after(10, Box::new(|_| {}));
        lp.turn(true)?;
    }
    {
        let mut tl = tool.borrow_mut();
        tl.counted.connected = n;
        tl.counted.connect_secs = t.elapsed().as_secs_f64();
    }
    all_ready.wait();
    // The phones sit quietly for 2.5 s before the first query, so that the
    // server's report shows what they cost it with nothing else going on.
    let quiet = Instant::now() + Duration::from_millis(2500);
    while Instant::now() < quiet {
        lp.after(10, Box::new(|_| {}));
        lp.turn(true)?;
    }
    let (cpu0, start) = (cpu(), Instant::now());
    let warm = tool.borrow().opts.warm;
    if warm > 0.0 {
        tool.borrow_mut().window_from =
            Some(start + Duration::from_secs_f64(warm));
    }
    let (secs, every, busy) = {
        let tl = tool.borrow();
        (tl.opts.secs, tl.opts.every, tl.opts.busy)
    };
    for k in 0..busy.min(n) {
        ask(&mut lp, &tool, k);
    }
    let mut turns_sent = 0u64;
    let end = start + Duration::from_secs_f64(secs);
    while Instant::now() < end {
        if let Some(ms) = every {
            // Every phone once every `ms`: by now, this many turns.
            let ms_since = start.elapsed().as_secs_f64() * 1000.0;
            let due = (ms_since * n as f64 / ms as f64) as u64;
            while turns_sent < due {
                let k = (turns_sent % n as u64) as usize;
                let waiting =
                    matches!(tool.borrow().phones[k].state, State::Waiting(..));
                if waiting {
                    tool.borrow_mut().counted.late += 1;
                } else {
                    ask(&mut lp, &tool, k);
                }
                turns_sent += 1;
            }
        }
        // Wake at least every ms, so the turns and the end come on time.
        lp.after(1, Box::new(|_| {}));
        lp.turn(true)?;
    }
    tool.borrow_mut().stop_sending = true;
    // The replies still on their way: at most 10 s more.
    let t = Instant::now();
    while outstanding(&tool) > 0 && t.elapsed() < Duration::from_secs(10) {
        lp.after(10, Box::new(|_| {}));
        lp.turn(true)?;
    }
    let mut tl = tool.borrow_mut();
    tl.counted.run_secs = start.elapsed().as_secs_f64();
    tl.counted.window_secs = (secs - warm).max(0.0);
    tl.counted.cpu_secs = cpu() - cpu0;
    tl.counted.resident_kib = resident_kib().unwrap_or(0);
    tl.counted.threads = 1;
    tl.counted.lost_lines = tl.phones.iter().filter(|p| p.failed).count();
    Ok(std::mem::take(&mut tl.counted))
}

/// One phone: connect (from a 127.1.0.x address when asked), send the
/// startup message, and hand the line to the loop.
fn call(
    lp: &mut Loop,
    from: Option<Ipv4Addr>,
    to: SocketAddr,
    hello: &[u8],
) -> io::Result<Phone> {
    let line = match (from, to) {
        (Some(ip), SocketAddr::V4(v4)) => connect_from(ip, v4)?,
        _ => TcpStream::connect(to)?,
    };
    let _ = line.set_nodelay(true);
    (&line).write_all(hello)?;
    line.set_nonblocking(true)?;
    let fd = line.as_raw_fd();
    lp.add(fd)?;
    Ok(Phone {
        line,
        fd,
        inb: InBuf::default(),
        out: WriteQueue::default(),
        state: State::Starting,
        failed: false,
    })
}

fn starting(tool: &Shared) -> usize {
    tool.borrow().starting
}

/// This thread's CPU time, in seconds.
fn cpu() -> f64 {
    thread_cpu().map_or(0.0, |t| t.as_secs_f64())
}

fn gone(tool: &Shared) -> usize {
    tool.borrow().gone
}

fn outstanding(tool: &Shared) -> usize {
    let tl = tool.borrow();
    tl.phones
        .iter()
        .filter(|p| matches!(p.state, State::Waiting(..)))
        .count()
}

/// Sends phone `k` its next query.
fn ask(lp: &mut Loop, tool: &Shared, k: usize) {
    {
        let tl = &mut *tool.borrow_mut();
        if tl.phones[k].state != State::Idle || tl.stop_sending {
            return;
        }
        let shards = tl.next_id.len();
        let s = k % shards;
        let read = !tl.opts.keep_acked
            && !tl.inserted[s].is_empty()
            && tl.dice.roll() % 100 < tl.opts.reads_percent;
        let (sql, id) = if read {
            let i = tl.dice.roll() as usize % tl.inserted[s].len();
            let id = tl.inserted[s][i];
            tl.counted.reads += 1;
            (format!("SELECT * FROM notices WHERE id = {id}"), None)
        } else {
            let id = tl.next_id[s];
            tl.next_id[s] += shards as i64;
            tl.counted.inserts += 1;
            (
                format!("INSERT INTO notices VALUES ({id}, '{}')", notice()),
                Some(id),
            )
        };
        tl.counted.sent += 1;
        let p = &mut tl.phones[k];
        p.out.push(pgwire::query(&sql));
        p.state = State::Waiting(Instant::now(), id);
    }
    serve(lp, tool, k);
}

/// Writes what phone `k` has queued and reads what the server sent, until
/// the kernel says "not now"; then asks the loop to call again.
fn serve(lp: &mut Loop, tool: &Shared, k: usize) {
    let mut again_now = false;
    {
        let tl = &mut *tool.borrow_mut();
        if tl.phones[k].state == State::Gone {
            return;
        }
        let p = &mut tl.phones[k];
        let wrote = p.out.write_to(&mut p.line);
        let mut broken = wrote.is_err();
        if let Ok(w) = &wrote
            && w.not_now
        {
            let t2 = Rc::clone(tool);
            lp.when_writable(p.fd, Box::new(move |lp| serve(lp, &t2, k)));
        }
        let mut buf = [0u8; 16 * 1024];
        while !broken {
            match p.line.read(&mut buf) {
                Ok(0) => broken = true,
                Ok(n) => p.inb.push(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => broken = true,
            }
        }
        loop {
            let m = match pgwire::next_from_server(&mut tl.phones[k].inb) {
                Ok(Some(m)) => m,
                Ok(None) => break,
                Err(_) => {
                    broken = true;
                    break;
                }
            };
            let (kind, body) = m;
            let state = tl.phones[k].state;
            match (kind, state) {
                (b'E', _) => tl.counted.errors += 1,
                (b'C', State::Waiting(_, Some(id))) => {
                    if body.starts_with(b"INSERT") {
                        let s = k % tl.inserted.len();
                        tl.inserted[s].push(id);
                        if tl.opts.keep_acked {
                            tl.counted.acked.push(id);
                        }
                    }
                }
                (b'Z', State::Starting) => {
                    tl.counted.ready += 1;
                    tl.starting -= 1;
                    tl.phones[k].state = State::Idle;
                }
                (b'Z', State::Waiting(sent, _)) => {
                    let us = sent.elapsed().as_micros().min(u32::MAX as u128);
                    tl.counted.took_us.push(us as u32);
                    let in_window = !tl.stop_sending
                        && tl.window_from.is_some_and(|w| Instant::now() >= w);
                    if in_window {
                        tl.counted.window_answered += 1;
                        tl.counted.window_us.push(us as u32);
                    }
                    match state {
                        State::Waiting(_, Some(_)) => &mut tl.counted.insert_us,
                        _ => &mut tl.counted.read_us,
                    }
                    .push(us as u32);
                    tl.counted.answered += 1;
                    tl.phones[k].state = State::Idle;
                    again_now = k < tl.opts.busy;
                }
                _ => {}
            }
        }
        if broken {
            if tl.phones[k].state == State::Starting {
                tl.starting -= 1;
            }
            tl.gone += 1;
        }
        let p = &mut tl.phones[k];
        if broken {
            p.failed = true;
            p.state = State::Gone;
            lp.forget(p.fd);
            let _ = p.line.shutdown(std::net::Shutdown::Both);
            return;
        }
        let t2 = Rc::clone(tool);
        lp.when_readable(p.fd, Box::new(move |lp| serve(lp, &t2, k)));
    }
    if again_now {
        ask(lp, tool, k);
    }
}

/// Chapter 15: one phone opens a session and reads what the startup
/// answer says about the shards (`mela_shards`, `mela_shard_port`), then
/// hangs up: (shards, port of shard 0).
pub fn which_shards(to: SocketAddr) -> io::Result<(usize, u16)> {
    let mut line = TcpStream::connect(to)?;
    line.set_read_timeout(Some(Duration::from_secs(10)))?;
    line.write_all(&pgwire::startup("khoya", "desk"))?;
    let mut inb = InBuf::default();
    let mut buf = [0u8; 4096];
    let (mut shards, mut port) = (None, None);
    loop {
        while let Some((kind, body)) = pgwire::next_from_server(&mut inb)
            .map_err(|e| io::Error::other(e.to_string()))?
        {
            if kind == b'S' {
                let mut parts = body.split(|b| *b == 0);
                let name = parts.next().unwrap_or_default();
                let value =
                    String::from_utf8_lossy(parts.next().unwrap_or_default());
                match name {
                    b"mela_shards" => shards = value.parse().ok(),
                    b"mela_shard_port" => port = value.parse().ok(),
                    _ => {}
                }
            }
            if kind == b'Z' {
                let _ = line.write_all(&pgwire::message(b'X', &[]));
                return match (shards, port) {
                    (Some(s), Some(p)) if s > 0 => Ok((s, p)),
                    _ => Err(io::Error::other(
                        "the server did not say where its shards are",
                    )),
                };
            }
        }
        let n = line.read(&mut buf)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        inb.push(&buf[..n]);
    }
}

/// The ids of every row: one phone, one `SELECT * FROM notices`, read
/// to the end (for the crash test's check).
pub fn every_id(to: SocketAddr) -> io::Result<Vec<i64>> {
    let mut line = TcpStream::connect(to)?;
    line.set_read_timeout(Some(Duration::from_secs(120)))?;
    line.write_all(&pgwire::startup("khoya", "desk"))?;
    let mut inb = InBuf::default();
    let mut buf = vec![0u8; 64 * 1024];
    let mut ids = Vec::new();
    let mut ready = 0;
    let mut asked = false;
    loop {
        while let Some((kind, body)) = pgwire::next_from_server(&mut inb)
            .map_err(|e| io::Error::other(e.to_string()))?
        {
            match kind {
                b'Z' => ready += 1,
                b'E' => return Err(io::Error::other("the server refused")),
                b'D' if body.len() > 6 => {
                    let len =
                        u32::from_be_bytes(body[2..6].try_into().unwrap());
                    let id = body.get(6..6 + len as usize).unwrap_or(&[]);
                    let id = String::from_utf8_lossy(id);
                    ids.push(
                        id.parse().map_err(|_| io::Error::other("an id"))?,
                    );
                }
                _ => {}
            }
        }
        if ready == 1 && !asked {
            line.write_all(&pgwire::query("SELECT * FROM notices"))?;
            asked = true;
        }
        if ready == 2 {
            line.write_all(&pgwire::message(b'X', &[]))?;
            return Ok(ids);
        }
        let n = line.read(&mut buf)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        inb.push(&buf[..n]);
    }
}
