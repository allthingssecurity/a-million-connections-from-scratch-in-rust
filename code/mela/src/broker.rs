//! Chapter 10: a message broker on chapter 8's loop, speaking RESP, the
//! protocol of Redis's clients. A phone SUBSCRIBEs to a channel; anyone
//! may PUBLISH to it; the broker pushes each message to every phone
//! subscribed to that channel at the moment it comes (and to no one else:
//! a message nobody listens for is gone).
//!
//! The message is encoded once and the same bytes go into every
//! subscriber's write queue (`--copy` gives each queue its own copy, to
//! measure the difference). A subscriber that does not read lets its queue
//! grow; it is cut off at a hard limit at once, or above a soft limit for
//! a while (a timer), as Redis does with `client-output-buffer-limit
//! pubsub 32mb 8mb 60`. And Chetan's phones: 100,000 subscribers that time
//! the announcement, and one phone that never reads.

use crate::buffer::{InBuf, WriteQueue};
use crate::echo::say;
use crate::resp::{self, Parser, RespError, Value};
use crate::runtime::Loop;
use crate::sys::connect::connect_from;
use crate::sys::memory::{peak_kib, resident_kib};
use crate::sys::sockopt::{Room, set_room};
use crate::timer::Ms;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

/// The desk's channel: khoya-paaya, "lost and found".
pub const CHANNEL: &str = "khoya-paaya";

/// One mebibyte, 1024 × 1024 bytes: what redis.conf means by "1mb".
pub const MB: usize = 1024 * 1024;

// --- the broker ---

/// How the broker runs.
#[derive(Clone, Debug)]
pub struct Options {
    /// Cut a subscriber off at once when this many bytes wait in its
    /// queue (0: never).
    pub hard: usize,
    /// ... or when at least this many have waited for `soft_for` (0:
    /// never).
    pub soft: usize,
    pub soft_for: Ms,
    /// Give every subscriber its own copy of each message.
    pub copy: bool,
    /// Chapter 5's `--sndbuf`: the kernel's room for each line's bytes.
    pub sndbuf: Option<usize>,
    /// Every read, command and write, for one phone in slow motion.
    pub show: bool,
}

/// What the broker has done, for its report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counts {
    phones: usize,
    subscribers: usize,
    commands: u64,
    publishes: u64,
    bad: u64,
    cut_off: u64,
}

/// Who listens on each channel: the phones, by their number.
type Channels = HashMap<Vec<u8>, BTreeMap<u64, Line>>;

/// What every line shares.
struct Site {
    opts: Options,
    channels: RefCell<Channels>,
    counts: Cell<Counts>,
    said: Cell<Counts>,
    next: Cell<u64>,
}

impl Site {
    fn count(&self, f: impl FnOnce(&mut Counts)) {
        let mut c = self.counts.get();
        f(&mut c);
        self.counts.set(c);
    }

    fn show(&self, what: &str) {
        if self.opts.show {
            say(what);
        }
    }

    /// Once a second, the first time and then if anything changed.
    fn report(&self) {
        let c = self.counts.get();
        if c != self.said.get() {
            self.said.set(c);
            say(&format!(
                "phones on the line: {}, subscribed: {}, channels: {}, \
                 commands: {}, publishes: {}, protocol errors: {}, cut off \
                 as slow: {}; resident {} KiB, at the most {} KiB",
                c.phones,
                c.subscribers,
                self.channels.borrow().len(),
                c.commands,
                c.publishes,
                c.bad,
                c.cut_off,
                resident_kib().unwrap_or(0),
                peak_kib().unwrap_or(0)
            ));
        }
    }
}

/// One phone's line, as the callbacks carry it.
struct Conn {
    n: u64,
    /// The socket; None once the broker has hung up.
    line: Option<TcpStream>,
    fd: RawFd,
    inb: InBuf,
    parser: Parser,
    out: WriteQueue,
    /// The channels this phone is subscribed to.
    subs: BTreeSet<Vec<u8>>,
    /// Hang up once the write queue is empty (QUIT, or a protocol error).
    closing: bool,
    /// Since when the queue has stayed at or above the soft limit.
    over_soft: Option<f64>,
}

type Line = Rc<RefCell<Conn>>;

/// The broker, on every listener, until the program stops.
pub fn serve(listeners: Vec<TcpListener>, opts: Options) -> io::Result<()> {
    let mut lp = Loop::new(1, opts.show)?;
    let site = Rc::new(Site {
        opts,
        channels: RefCell::new(HashMap::new()),
        counts: Cell::new(Counts::default()),
        said: Cell::new(Counts {
            phones: usize::MAX,
            ..Counts::default()
        }),
        next: Cell::new(0),
    });
    for l in listeners {
        l.set_nonblocking(true)?;
        lp.add_listener(l.as_raw_fd())?;
        on_call(&mut lp, &site, Rc::new(l));
    }
    every_second(&mut lp, Rc::clone(&site));
    lp.run()
}

fn every_second(lp: &mut Loop, site: Rc<Site>) {
    lp.after(
        1000,
        Box::new(move |lp| {
            site.report();
            every_second(lp, site);
        }),
    );
}

/// Calls coming in: take them all, then ask to be called again.
fn on_call(lp: &mut Loop, site: &Rc<Site>, l: Rc<TcpListener>) {
    loop {
        match l.accept() {
            Ok((line, from)) => {
                if let Err(e) = welcome(lp, site, line, from) {
                    say(&format!("a phone from {from}: {e}"));
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => {
                say(&format!("accept: {e}"));
                break;
            }
        }
    }
    let (fd, site) = (l.as_raw_fd(), Rc::clone(site));
    lp.when_readable(fd, Box::new(move |lp| on_call(lp, &site, l)));
}

fn welcome(
    lp: &mut Loop,
    site: &Rc<Site>,
    line: TcpStream,
    from: SocketAddr,
) -> io::Result<()> {
    line.set_nonblocking(true)?;
    let fd = line.as_raw_fd();
    if let Some(bytes) = site.opts.sndbuf {
        set_room(fd, Room::Out, bytes)?;
    }
    lp.add(fd)?;
    let n = site.next.get() + 1;
    site.next.set(n);
    site.count(|c| c.phones += 1);
    site.show(&format!("phone {n}: accepted from {from}, fd {fd}"));
    let c = Rc::new(RefCell::new(Conn {
        n,
        line: Some(line),
        fd,
        inb: InBuf::default(),
        parser: Parser::default(),
        out: WriteQueue::default(),
        subs: BTreeSet::new(),
        closing: false,
        over_soft: None,
    }));
    drive(lp, site, &c);
    Ok(())
}

/// Calls `drive` again later, from a callback.
fn again(site: &Rc<Site>, c: &Line) -> Box<dyn FnOnce(&mut Loop)> {
    let (site, c) = (Rc::clone(site), Rc::clone(c));
    Box::new(move |lp| drive(lp, &site, &c))
}

/// Everything a line can do now, as in chapter 9: send what is queued,
/// carry out the next whole command, read more; one command a turn.
fn drive(lp: &mut Loop, site: &Rc<Site>, c: &Line) {
    loop {
        if c.borrow().line.is_none() {
            return;
        }
        match flush(site, c) {
            Err(_) => return hang_up(lp, site, c, "the phone hung up"),
            Ok(false) => {
                level(lp, site, c);
                if c.borrow().line.is_none() {
                    return; // cut off: over the hard limit
                }
                let fd = c.borrow().fd;
                lp.when_writable(fd, again(site, c));
                return;
            }
            Ok(true) => level(lp, site, c),
        }
        if c.borrow().closing {
            return hang_up(lp, site, c, "QUIT or a protocol error");
        }
        let parsed = {
            let cn = &mut *c.borrow_mut();
            cn.parser.next(&mut cn.inb)
        };
        match parsed {
            Err(e) => {
                refuse(site, c, &e);
                continue; // send the error, then hang up
            }
            Ok(Some(args)) => {
                command(lp, site, c, args);
                lp.soon(again(site, c));
                return;
            }
            Ok(None) => {}
        }
        let read = {
            let cn = &mut *c.borrow_mut();
            match cn.line.as_mut() {
                Some(line) => lp.read(line, &mut cn.inb),
                None => return,
            }
        };
        match read {
            Ok(0) => return hang_up(lp, site, c, "the phone hung up"),
            Ok(n) => {
                if site.opts.show {
                    let cn = c.borrow();
                    let w = cn.inb.waiting();
                    let tail = &w[w.len().saturating_sub(n)..];
                    say(&format!(
                        "phone {}: read {n} bytes: {}",
                        cn.n,
                        escaped(tail, 72)
                    ));
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let fd = c.borrow().fd;
                lp.when_readable(fd, again(site, c));
                return;
            }
            Err(_) => return hang_up(lp, site, c, "a read failed"),
        }
    }
}

/// Bytes as a person reads them: CR as \r, LF as \n, at most `most`.
pub fn escaped(b: &[u8], most: usize) -> String {
    let mut s: String = b
        .iter()
        .take(most)
        .flat_map(|&x| std::ascii::escape_default(x))
        .map(char::from)
        .collect();
    if b.len() > most {
        s.push_str(&format!("... ({} bytes)", b.len()));
    }
    s
}

/// Writes from the write queue until it is empty (true) or the kernel
/// says "not now" (false).
fn flush(site: &Site, c: &Line) -> io::Result<bool> {
    let cn = &mut *c.borrow_mut();
    let Some(line) = cn.line.as_mut() else {
        return Ok(true);
    };
    if cn.out.is_empty() {
        return Ok(true);
    }
    let wrote = cn.out.write_to(line)?;
    if site.opts.show {
        for w in &wrote.writes {
            say(&format!("phone {}: write -> {w} bytes", cn.n));
        }
        if wrote.not_now {
            say(&format!(
                "phone {}: write -> not now; {} bytes queued",
                cn.n,
                cn.out.len()
            ));
        }
    }
    Ok(!wrote.not_now && cn.out.is_empty())
}

/// The two limits on a subscriber's queue. Over the hard one: cut off now.
/// At or over the soft one: start its clock, once, and set an alarm for
/// when it runs out (chapter 6's timer; no cancel: an alarm whose clock
/// was stopped finds `over_soft` changed and does nothing). Under it:
/// stop the clock.
fn level(lp: &mut Loop, site: &Rc<Site>, c: &Line) {
    let (queued, n) = {
        let cn = c.borrow();
        if cn.line.is_none() {
            return;
        }
        (cn.out.len(), cn.n)
    };
    let o = &site.opts;
    if o.hard > 0 && queued >= o.hard {
        site.count(|k| k.cut_off += 1);
        say(&format!(
            "phone {n}: {queued} bytes queued, at or over the hard limit of \
             {}; cut off",
            o.hard
        ));
        return hang_up(lp, site, c, "over the hard limit");
    }
    let now = lp.now();
    let mut cn = c.borrow_mut();
    if o.soft == 0 || queued < o.soft {
        cn.over_soft = None;
        return;
    }
    if cn.over_soft.is_some() {
        return; // its clock is running
    }
    cn.over_soft = Some(now);
    site.show(&format!(
        "phone {n}: {queued} bytes queued, over the soft limit of {}: \
         {} ms on the clock",
        o.soft, o.soft_for
    ));
    let (s, k) = (Rc::clone(site), Rc::clone(c));
    lp.after(
        o.soft_for,
        Box::new(move |lp| {
            let (over, queued) = {
                let cn = k.borrow();
                (cn.over_soft == Some(now), cn.out.len())
            };
            if over && k.borrow().line.is_some() {
                s.count(|x| x.cut_off += 1);
                say(&format!(
                    "phone {n}: {queued} bytes queued, over the soft limit \
                     of {} for {:.3} s; cut off",
                    s.opts.soft,
                    (lp.now() - now) / 1000.0
                ));
                hang_up(lp, &s, &k, "over the soft limit for too long");
            }
        }),
    );
}

/// The broker hangs up: the loop forgets the line, the socket closes, and
/// the phone leaves every channel it was on.
fn hang_up(lp: &mut Loop, site: &Site, c: &Line, why: &str) {
    let mut cn = c.borrow_mut();
    let Some(line) = cn.line.take() else {
        return;
    };
    lp.forget(cn.fd);
    drop(line);
    let subs = std::mem::take(&mut cn.subs);
    if !subs.is_empty() {
        site.count(|k| k.subscribers -= 1);
    }
    let mut channels = site.channels.borrow_mut();
    for ch in subs {
        if let Some(phones) = channels.get_mut(&ch) {
            phones.remove(&cn.n);
            if phones.is_empty() {
                channels.remove(&ch);
            }
        }
    }
    cn.out = WriteQueue::default(); // what it never read goes now
    site.count(|k| k.phones -= 1);
    site.show(&format!("phone {}: hung up: {why}", cn.n));
}

/// Bytes mela cannot read as RESP: say what was wrong, then hang up (the
/// bytes after it cannot be trusted to start a command). Never a panic.
fn refuse(site: &Site, c: &Line, e: &RespError) {
    site.count(|k| k.bad += 1);
    let mut cn = c.borrow_mut();
    say(&format!("phone {}: protocol error: {e}; hanging up", cn.n));
    let mut out = Vec::new();
    resp::encode(
        &Value::Error(format!("ERR Protocol error: {}", e.why)),
        &mut out,
    );
    cn.out.push(out);
    cn.closing = true;
}

fn reply(c: &Line, v: &Value) {
    let mut out = Vec::new();
    resp::encode(v, &mut out);
    c.borrow_mut().out.push(out);
}

fn error(c: &Line, text: String) {
    reply(c, &Value::Error(text));
}

/// One whole command.
fn command(lp: &mut Loop, site: &Rc<Site>, c: &Line, args: Vec<Vec<u8>>) {
    site.count(|k| k.commands += 1);
    let name = String::from_utf8_lossy(&args[0]).to_ascii_uppercase();
    let (n, subscribed) = {
        let cn = c.borrow();
        (cn.n, !cn.subs.is_empty())
    };
    if site.opts.show {
        let words: Vec<String> =
            args[1..].iter().map(|a| escaped(a, 24)).collect();
        say(&format!("phone {n}: command {name} {}", words.join(" ")));
    }
    let lower = name.to_ascii_lowercase();
    let k = args.len();
    match name.as_str() {
        "PING" if k <= 2 => {
            let said = args.get(1).cloned();
            if subscribed {
                // RESP2, subscribed: an array, "pong" and the text or "".
                let v = Value::Array(Some(vec![
                    Value::Bulk(Some(b"pong".to_vec())),
                    Value::Bulk(Some(said.unwrap_or_default())),
                ]));
                reply(c, &v);
            } else if let Some(s) = said {
                reply(c, &Value::Bulk(Some(s)));
            } else {
                reply(c, &Value::Simple("PONG".into()));
            }
        }
        "SUBSCRIBE" if k >= 2 => {
            for ch in &args[1..] {
                subscribe(site, c, ch);
            }
        }
        "UNSUBSCRIBE" => {
            let chans: Vec<Vec<u8>> = if k == 1 {
                c.borrow().subs.iter().cloned().collect()
            } else {
                args[1..].to_vec()
            };
            if chans.is_empty() {
                c.borrow_mut().out.push(resp::subscribed(
                    "unsubscribe",
                    None,
                    0,
                ));
            }
            for ch in &chans {
                unsubscribe(site, c, ch);
            }
        }
        "QUIT" => {
            reply(c, &Value::Simple("OK".into()));
            c.borrow_mut().closing = true;
        }
        _ if subscribed => error(
            c,
            format!(
                "ERR Can't execute '{lower}': only SUBSCRIBE, UNSUBSCRIBE, \
                 PING and QUIT are allowed once subscribed"
            ),
        ),
        "PUBLISH" if k == 3 => {
            let to = publish(lp, site, &args[1], &args[2]);
            reply(c, &Value::Integer(to as i64));
        }
        "PING" | "SUBSCRIBE" | "PUBLISH" => error(
            c,
            format!("ERR wrong number of arguments for '{lower}' command"),
        ),
        _ => error(
            c,
            format!("ERR unknown command '{}'", escaped(&args[0], 40)),
        ),
    }
}

fn subscribe(site: &Site, c: &Line, ch: &[u8]) {
    let (n, first, count) = {
        let mut cn = c.borrow_mut();
        let first = cn.subs.is_empty();
        cn.subs.insert(ch.to_vec());
        (cn.n, first, cn.subs.len())
    };
    if first {
        site.count(|k| k.subscribers += 1);
    }
    site.channels
        .borrow_mut()
        .entry(ch.to_vec())
        .or_default()
        .insert(n, Rc::clone(c));
    c.borrow_mut()
        .out
        .push(resp::subscribed("subscribe", Some(ch), count));
}

fn unsubscribe(site: &Site, c: &Line, ch: &[u8]) {
    let (n, was, count) = {
        let mut cn = c.borrow_mut();
        let was = cn.subs.remove(ch);
        (cn.n, was, cn.subs.len())
    };
    if was {
        let mut channels = site.channels.borrow_mut();
        if let Some(phones) = channels.get_mut(ch) {
            phones.remove(&n);
            if phones.is_empty() {
                channels.remove(ch);
            }
        }
        if count == 0 {
            site.count(|k| k.subscribers -= 1);
        }
    }
    c.borrow_mut()
        .out
        .push(resp::subscribed("unsubscribe", Some(ch), count));
}

/// PUBLISH: the message, encoded once, into the queue of every phone on
/// the channel; then every queue written, as far as the kernel takes it.
/// Returns how many phones it went to.
fn publish(lp: &mut Loop, site: &Rc<Site>, ch: &[u8], payload: &[u8]) -> usize {
    site.count(|k| k.publishes += 1);
    let phones: Vec<Line> = match site.channels.borrow().get(ch) {
        Some(p) => p.values().cloned().collect(),
        None => return 0,
    };
    let before = resident_kib().unwrap_or(0);
    let t = Instant::now();
    let push: Rc<[u8]> = resp::message(ch, payload).into();
    for p in &phones {
        let mut pn = p.borrow_mut();
        if site.opts.copy {
            pn.out.push(push.to_vec());
        } else {
            pn.out.push_shared(Rc::clone(&push));
        }
    }
    let queued = t.elapsed();
    let full = resident_kib().unwrap_or(0);
    let t = Instant::now();
    let mut waiting = 0;
    for p in &phones {
        match flush(site, p) {
            Err(_) => hang_up(lp, site, p, "the phone hung up"),
            Ok(done) => {
                level(lp, site, p);
                let pn = p.borrow();
                if !done && pn.line.is_some() {
                    waiting += 1;
                    let fd = pn.fd;
                    drop(pn);
                    lp.when_writable(fd, again(site, p));
                }
            }
        }
    }
    let written = t.elapsed();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    say(&format!(
        "PUBLISH {}: {} subscribers; the message is {} bytes, made once{}; \
         queued in {:.3} ms, written in {:.3} ms; {waiting} queues not empty \
         yet; resident {before} KiB before, {full} KiB with every queue full",
        escaped(ch, 40),
        phones.len(),
        push.len(),
        if site.opts.copy {
            " and copied into each queue"
        } else {
            " and shared by every queue"
        },
        ms(queued),
        ms(written),
    ));
    phones.len()
}

// --- Chetan's phones ---

/// The publish of one run, as Chetan's subscribers saw it.
#[derive(Debug, Default)]
pub struct Arrivals {
    /// What the broker said to PUBLISH: how many it sent the message to.
    pub reply: i64,
    /// Each phone's wait, from the moment before PUBLISH was written to
    /// its last byte of the message, in ms, sorted.
    pub ms: Vec<f64>,
    /// Phones that never had it (cut off, or the run timed out).
    pub missing: usize,
}

/// What `fanout` did.
#[derive(Debug, Default)]
pub struct Fanned {
    pub connected: usize,
    pub failed: usize,
    pub first_error: Option<String>,
    /// From the first call to the last subscriber's "subscribe" answer.
    pub subscribe_secs: f64,
    pub runs: Vec<Arrivals>,
    /// One more phone asked PING every millisecond during the runs: how
    /// long each PONG took, in ms, sorted.
    pub pings: Vec<f64>,
}

/// A thread's report to `fanout`.
enum Said {
    Ready {
        connected: usize,
        failed: usize,
        error: Option<String>,
    },
    Run {
        run: usize,
        at: Vec<Instant>,
        missing: usize,
    },
}

/// One of a thread's phones: how far into the stream it expects it is.
struct Phone {
    line: TcpStream,
    /// Bytes read so far: the "subscribe" answer, then one message a run.
    pos: usize,
    gone: bool,
}

/// Chetan's subscribers: `phones` phones, shared out over `threads`
/// threads, each with a poller of its own; phone k calls from 127.1.0.x,
/// x = 1 + k % `from_ips`, when `from_ips` is not 0 (Linux only). Each
/// subscribes to the channel; then one more phone publishes `payload`
/// `times` times, and every subscriber notes when the whole message is in
/// (and that every byte is the one expected).
pub fn fanout(
    to: SocketAddr,
    from_ips: usize,
    phones: usize,
    threads: usize,
    times: usize,
    payload: &[u8],
) -> io::Result<Fanned> {
    let hello = resp::subscribed("subscribe", Some(CHANNEL.as_bytes()), 1);
    let msg = resp::message(CHANNEL.as_bytes(), payload);
    let (hello, msg) = (Arc::new(hello), Arc::new(msg));
    let stop = Arc::new(AtomicBool::new(false));
    let (tell, heard) = mpsc::channel();
    let started = Instant::now();
    let mut handles = Vec::new();
    for t in 0..threads {
        let mine: Vec<usize> = (t..phones).step_by(threads).collect();
        let (hello, msg, stop, tell) =
            (hello.clone(), msg.clone(), stop.clone(), tell.clone());
        handles.push(thread::spawn(move || {
            listen(to, from_ips, mine, &hello, &msg, times, &stop, &tell)
        }));
    }
    drop(tell);
    let mut f = Fanned::default();
    for _ in 0..threads {
        match heard.recv_timeout(Duration::from_secs(600)) {
            Ok(Said::Ready {
                connected,
                failed,
                error,
            }) => {
                f.connected += connected;
                f.failed += failed;
                if f.first_error.is_none() {
                    f.first_error = error;
                }
            }
            _ => return Err(io::Error::other("a thread never got ready")),
        }
    }
    f.subscribe_secs = started.elapsed().as_secs_f64();
    let pinger = {
        let (mut line, stop) = (TcpStream::connect(to)?, stop.clone());
        line.set_nodelay(true)?;
        line.set_read_timeout(Some(Duration::from_secs(120)))?;
        thread::spawn(move || {
            let (ask, mut back, mut took) =
                (resp::command(&[b"PING"]), Vec::new(), Vec::new());
            while !stop.load(Ordering::Relaxed) {
                let t = Instant::now();
                if line.write_all(&ask).is_err()
                    || read_value(&mut line, &mut back).is_err()
                {
                    break;
                }
                took.push(t.elapsed().as_secs_f64() * 1e3);
                thread::sleep(Duration::from_millis(1));
            }
            took
        })
    };
    let mut publisher = TcpStream::connect(to)?;
    publisher.set_nodelay(true)?;
    publisher.set_read_timeout(Some(Duration::from_secs(120)))?;
    let wire = resp::command(&[b"PUBLISH", CHANNEL.as_bytes(), payload]);
    let mut back = Vec::new();
    for run in 0..times {
        thread::sleep(Duration::from_millis(500)); // let both sides settle
        let start = Instant::now();
        publisher.write_all(&wire)?;
        let reply = match read_value(&mut publisher, &mut back)? {
            Value::Integer(n) => n,
            v => return Err(io::Error::other(format!("PUBLISH: {v:?}"))),
        };
        let mut arr = Arrivals {
            reply,
            ..Arrivals::default()
        };
        let mut heard_from = 0;
        while heard_from < threads {
            match heard.recv_timeout(Duration::from_secs(120)) {
                Ok(Said::Run {
                    run: r,
                    at,
                    missing,
                }) if r == run => {
                    arr.ms.extend(at.iter().map(|i| {
                        i.saturating_duration_since(start).as_secs_f64() * 1e3
                    }));
                    arr.missing += missing;
                    heard_from += 1;
                }
                Ok(_) => {}
                Err(_) => {
                    arr.missing = phones - arr.ms.len();
                    break;
                }
            }
        }
        arr.ms.sort_by(f64::total_cmp);
        f.runs.push(arr);
    }
    stop.store(true, Ordering::Relaxed);
    f.pings = pinger.join().unwrap_or_default();
    f.pings.sort_by(f64::total_cmp);
    for h in handles {
        let _ = h.join();
    }
    Ok(f)
}

/// Reads one whole RESP value from a blocking line.
pub fn read_value(
    line: &mut TcpStream,
    buf: &mut Vec<u8>,
) -> io::Result<Value> {
    let mut chunk = [0u8; 4096];
    loop {
        match resp::value(buf) {
            Ok(Some((v, used))) => {
                buf.drain(..used);
                return Ok(v);
            }
            Ok(None) => {}
            Err(e) => return Err(io::Error::other(e.to_string())),
        }
        let n = line.read(&mut chunk)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// The address phone `k` calls from, when spread over `from_ips`.
fn caller(k: usize, from_ips: usize) -> Ipv4Addr {
    Ipv4Addr::new(127, 1, 0, 1 + (k % from_ips) as u8)
}

/// One of Chetan's threads: call and subscribe its phones, say "ready",
/// then read until told to stop, reporting each run once every phone of
/// its own has the whole message (or is gone).
#[allow(clippy::too_many_arguments)]
fn listen(
    to: SocketAddr,
    from_ips: usize,
    mine: Vec<usize>,
    hello: &[u8],
    msg: &[u8],
    times: usize,
    stop: &AtomicBool,
    tell: &mpsc::Sender<Said>,
) {
    let mut poller = match crate::poller::Poller::new(1024) {
        Ok(p) => p,
        Err(e) => {
            let _ = tell.send(Said::Ready {
                connected: 0,
                failed: mine.len(),
                error: Some(e.to_string()),
            });
            return;
        }
    };
    let ask = resp::command(&[b"SUBSCRIBE", CHANNEL.as_bytes()]);
    let (mut phones, mut by_fd) = (Vec::new(), Vec::<usize>::new());
    let (mut failed, mut error) = (0, None);
    for &k in &mine {
        let called = match (to, from_ips) {
            (SocketAddr::V4(v4), n) if n > 0 => connect_from(caller(k, n), v4),
            _ => TcpStream::connect(to),
        };
        let ok = called.and_then(|mut line| {
            line.write_all(&ask)?;
            line.set_nonblocking(true)?;
            poller.watch(line.as_raw_fd(), crate::poller::Trigger::Level)?;
            Ok(line)
        });
        match ok {
            Ok(line) => {
                let fd = line.as_raw_fd() as usize;
                if by_fd.len() <= fd {
                    by_fd.resize(fd + 1, usize::MAX);
                }
                by_fd[fd] = phones.len();
                phones.push(Phone {
                    line,
                    pos: 0,
                    gone: false,
                });
            }
            Err(e) => {
                failed += 1;
                error.get_or_insert(e.to_string());
            }
        }
    }
    let total = phones.len();
    let mut at: Vec<Vec<Instant>> = (0..times).map(|_| Vec::new()).collect();
    let mut gone = 0;
    let mut said_ready = false;
    let mut next_run = 0;
    let mut buf = vec![0u8; 64 * 1024];
    let (h, m) = (hello.len(), msg.len());
    loop {
        if !said_ready {
            let ready = phones.iter().filter(|p| p.gone || p.pos >= h).count();
            if ready == total {
                said_ready = true;
                let _ = tell.send(Said::Ready {
                    connected: total,
                    failed,
                    error: error.take(),
                });
            }
        }
        while next_run < times && at[next_run].len() + gone >= total {
            let _ = tell.send(Said::Run {
                run: next_run,
                at: std::mem::take(&mut at[next_run]),
                missing: gone,
            });
            next_run += 1;
        }
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let lit = match poller.wait(50) {
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        for i in 0..lit {
            let fd = poller.lit(i).fd as usize;
            let Some(&k) = by_fd.get(fd) else { continue };
            let Some(p) = phones.get_mut(k) else { continue };
            if p.gone {
                continue;
            }
            loop {
                match p.line.read(&mut buf) {
                    Ok(0) => {
                        p.gone = true;
                        gone += 1;
                        let _ = poller.change(fd as RawFd, false, false);
                        break;
                    }
                    Ok(n) => {
                        let done_before = p.pos.saturating_sub(h) / m;
                        let ok = expected(hello, msg, p.pos, &buf[..n]);
                        p.pos += n;
                        let now = Instant::now();
                        let done = if p.pos >= h { (p.pos - h) / m } else { 0 };
                        if !ok {
                            // A wrong byte: count the phone as missing.
                            p.gone = true;
                            gone += 1;
                            break;
                        }
                        let first = done_before.min(times);
                        for when in &mut at[first..done.min(times)] {
                            when.push(now);
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(_) => {
                        p.gone = true;
                        gone += 1;
                        break;
                    }
                }
            }
        }
    }
}

/// True if `got`, read at `pos` of the stream, is what the broker should
/// send there: the "subscribe" answer, then the message again and again.
fn expected(hello: &[u8], msg: &[u8], pos: usize, got: &[u8]) -> bool {
    let mut at = pos;
    let mut rest = got;
    while !rest.is_empty() {
        let want: &[u8] = if at < hello.len() {
            &hello[at..]
        } else {
            &msg[(at - hello.len()) % msg.len()..]
        };
        let n = want.len().min(rest.len());
        if want[..n] != rest[..n] {
            return false;
        }
        at += n;
        rest = &rest[n..];
    }
    true
}

/// What `slow` saw.
#[derive(Debug, Default)]
pub struct Slowed {
    /// Photos published while the slow phone was still subscribed.
    pub photos: usize,
    /// Short messages published after the photos, the same way.
    pub texts: usize,
    /// Seconds from the first photo to the first reply of 0 (the slow
    /// phone gone), if it came.
    pub cut_after: Option<f64>,
    /// Seconds from the last photo to that reply.
    pub after_photos: Option<f64>,
    /// What the slow phone read once it finally read: the bytes, and
    /// whether its line had ended.
    pub read_later: usize,
    pub ended: bool,
}

/// The phone that never reads: it subscribes, takes the "subscribe"
/// answer, and reads nothing more; its kernel's room for incoming bytes is
/// `rcvbuf`. Another phone publishes `photos` photos one after another
/// (each waiting for its reply), then, every `every` ms, Gudiya's text,
/// for at most `secs` seconds, until a reply says 0: the broker has cut
/// the slow phone off.
pub fn slow(
    to: SocketAddr,
    rcvbuf: usize,
    photos: usize,
    every: Duration,
    secs: f64,
    payload: &[u8],
    text: &[u8],
) -> io::Result<Slowed> {
    let mut phone = TcpStream::connect(to)?;
    set_room(phone.as_raw_fd(), Room::In, rcvbuf)?;
    phone.write_all(&resp::command(&[b"SUBSCRIBE", CHANNEL.as_bytes()]))?;
    let mut buf = Vec::new();
    read_value(&mut phone, &mut buf)?; // the "subscribe" answer, then no more
    let mut publisher = TcpStream::connect(to)?;
    publisher.set_nodelay(true)?;
    publisher.set_read_timeout(Some(Duration::from_secs(30)))?;
    let mut back = Vec::new();
    let mut send = |what: &[u8]| -> io::Result<i64> {
        publisher.write_all(&resp::command(&[
            b"PUBLISH",
            CHANNEL.as_bytes(),
            what,
        ]))?;
        match read_value(&mut publisher, &mut back)? {
            Value::Integer(n) => Ok(n),
            v => Err(io::Error::other(format!("PUBLISH: {v:?}"))),
        }
    };
    let mut s = Slowed::default();
    let first = Instant::now();
    let mut last_photo = first;
    for _ in 0..photos {
        if send(payload)? == 0 {
            s.cut_after = Some(first.elapsed().as_secs_f64());
            s.after_photos = Some(0.0);
            break;
        }
        s.photos += 1;
        last_photo = Instant::now();
    }
    while s.cut_after.is_none() && first.elapsed().as_secs_f64() < secs {
        thread::sleep(every);
        if send(text)? == 0 {
            s.cut_after = Some(first.elapsed().as_secs_f64());
            s.after_photos = Some(last_photo.elapsed().as_secs_f64());
        } else {
            s.texts += 1;
        }
    }
    // Now, at last, the slow phone reads: what the kernel kept for it,
    // and whether its line has ended.
    phone.set_read_timeout(Some(Duration::from_secs(2)))?;
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match phone.read(&mut chunk) {
            Ok(0) => {
                s.ended = true;
                break;
            }
            Ok(n) => s.read_later += n,
            Err(e) if e.kind() == ErrorKind::ConnectionReset => {
                s.ended = true;
                break;
            }
            Err(_) => break,
        }
    }
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, photo};

    fn start(opts: Options) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        thread::spawn(move || serve(vec![l], opts));
        to
    }

    fn plain() -> Options {
        Options {
            hard: 32 * MB,
            soft: 8 * MB,
            soft_for: 60_000,
            copy: false,
            sndbuf: None,
            show: false,
        }
    }

    fn ask(line: &mut TcpStream, buf: &mut Vec<u8>, args: &[&[u8]]) -> Value {
        line.write_all(&resp::command(args)).unwrap();
        read_value(line, buf).unwrap()
    }

    #[test]
    fn subscribe_publish_and_ping() {
        let to = start(plain());
        let (mut sub, mut sb) = (TcpStream::connect(to).unwrap(), Vec::new());
        let v = ask(&mut sub, &mut sb, &[b"SUBSCRIBE", b"khoya-paaya"]);
        assert_eq!(
            resp::show(&v),
            "1) \"subscribe\"\n2) \"khoya-paaya\"\n3) (integer) 1"
        );
        let (mut publ, mut pb) = (TcpStream::connect(to).unwrap(), Vec::new());
        let n = ask(
            &mut publ,
            &mut pb,
            &[b"PUBLISH", b"khoya-paaya", GUDIYA.as_bytes()],
        );
        assert_eq!(n, Value::Integer(1));
        let got = read_value(&mut sub, &mut sb).unwrap();
        let mut want = Vec::new();
        resp::encode(&got, &mut want);
        assert_eq!(want, resp::message(b"khoya-paaya", GUDIYA.as_bytes()));
        // PING in subscribed mode: an array.
        let v = ask(&mut sub, &mut sb, &[b"PING"]);
        assert_eq!(resp::show(&v), "1) \"pong\"\n2) \"\"");
        // Not allowed while subscribed.
        let v = ask(&mut sub, &mut sb, &[b"PUBLISH", b"x", b"y"]);
        assert!(matches!(v, Value::Error(_)));
        // Inline, from a person, on the publisher's line.
        publ.write_all(b"PING\r\n").unwrap();
        assert_eq!(
            read_value(&mut publ, &mut pb).unwrap(),
            Value::Simple("PONG".into())
        );
        let v = ask(&mut sub, &mut sb, &[b"UNSUBSCRIBE"]);
        assert_eq!(
            resp::show(&v),
            "1) \"unsubscribe\"\n2) \"khoya-paaya\"\n3) (integer) 0"
        );
        let n = ask(
            &mut publ,
            &mut pb,
            &[b"PUBLISH", b"khoya-paaya", b"anyone?"],
        );
        assert_eq!(n, Value::Integer(0)); // nobody listens: the message is gone
    }

    #[test]
    fn a_phone_that_hangs_up_leaves_its_channels() {
        let to = start(plain());
        let (mut publ, mut pb) = (TcpStream::connect(to).unwrap(), Vec::new());
        {
            let (mut sub, mut sb) =
                (TcpStream::connect(to).unwrap(), Vec::new());
            ask(
                &mut sub,
                &mut sb,
                &[b"SUBSCRIBE", b"khoya-paaya", b"ghat-3"],
            );
            read_value(&mut sub, &mut sb).unwrap(); // the second answer
        } // hangs up
        let mut n = Value::Integer(-1);
        for _ in 0..100 {
            n = ask(&mut publ, &mut pb, &[b"PUBLISH", b"ghat-3", b"x"]);
            if n == Value::Integer(0) {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(n, Value::Integer(0));
    }

    #[test]
    fn garbage_closes_only_its_own_line() {
        let to = start(plain());
        let (mut good, mut gb) = (TcpStream::connect(to).unwrap(), Vec::new());
        assert_eq!(
            ask(&mut good, &mut gb, &[b"PING"]),
            Value::Simple("PONG".into())
        );
        let mut bad = TcpStream::connect(to).unwrap();
        bad.write_all(b"*2\r\n$4\r\nPING\r\n+hello\r\n").unwrap();
        let mut back = Vec::new();
        bad.read_to_end(&mut back).unwrap(); // ends: the broker hung up
        assert!(
            back.starts_with(b"-ERR Protocol error: expected '$'"),
            "{back:?}"
        );
        assert_eq!(
            ask(&mut good, &mut gb, &[b"PING"]),
            Value::Simple("PONG".into())
        );
    }

    #[test]
    fn a_slow_phone_is_cut_off_at_the_hard_limit() {
        // Limits small enough for a test: 1 MiB hard, no soft.
        let to = start(Options {
            hard: MB,
            soft: 0,
            sndbuf: Some(16 * 1024),
            ..plain()
        });
        let s = slow(
            to,
            4096,
            200,
            Duration::from_millis(10),
            5.0,
            &photo(),
            b"x",
        )
        .unwrap();
        // 1 MiB is 34.08 photos of 30,765 bytes; the kernel holds a few more.
        assert!(s.cut_after.is_some(), "{s:?}");
        assert!(s.photos >= 34 && s.photos < 60, "{s:?}");
        assert!(s.ended, "{s:?}");
    }

    #[test]
    fn a_slow_phone_is_cut_off_after_the_soft_time() {
        // The kernels on both ends keep some of the photos (on the Mac,
        // over half a megabyte): 100 photos, 3 MB, keep the queue above
        // the soft limit of 1 MiB.
        let to = start(Options {
            hard: 0,
            soft: MB,
            soft_for: 300,
            sndbuf: Some(16 * 1024),
            ..plain()
        });
        let s = slow(
            to,
            4096,
            100,
            Duration::from_millis(50),
            5.0,
            &photo(),
            b"x",
        )
        .unwrap();
        assert_eq!(s.photos, 100, "{s:?}");
        let after = s.after_photos.unwrap();
        assert!((0.1..2.0).contains(&after), "{s:?}");
    }

    #[test]
    fn a_hundred_subscribers_share_one_message() {
        for copy in [false, true] {
            let to = start(Options { copy, ..plain() });
            let f = fanout(to, 0, 100, 2, 2, &photo()).unwrap();
            assert_eq!(f.connected, 100);
            for run in &f.runs {
                assert_eq!(run.reply, 100);
                assert_eq!((run.ms.len(), run.missing), (100, 0));
            }
        }
    }

    #[test]
    fn the_stream_is_checked_byte_by_byte() {
        let (h, m) = (b"hi".as_slice(), b"abc".as_slice());
        assert!(expected(h, m, 0, b"hiabcab"));
        assert!(expected(h, m, 4, b"cabca"));
        assert!(!expected(h, m, 4, b"cbb"));
    }
}
