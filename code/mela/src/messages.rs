//! Chapter 5: the event loop for whole messages. Every phone gets an input
//! buffer, which keeps the pieces of a message until all of it is in, and a
//! write queue, which keeps the part of a reply the kernel has not taken.
//! The loop asks the kernel for "room to write" only while a queue is not
//! empty, and a queue can be capped: when it is full, the loop stops
//! reading from that phone (or hangs up on it).
//!
//! Also here: Chetan's phone on the weak network (`mela weak`), which
//! sends in pieces and reads slowly, to make all of this happen on demand.

use crate::buffer::{InBuf, WriteQueue, frame};
use crate::echo::{GUDIYA, photo, say};
use crate::poller::{KERNEL, Lit, Poller, Trigger};
use crate::readiness::accept;
use crate::sys::cpu::own_cpu;
use crate::sys::memory::resident_kib;
use crate::sys::sockopt::{self, Room};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

/// The most one read takes: 64 KiB.
pub const READ_MAX: usize = 64 * 1024;

/// What the loop does when a phone's write queue reaches the cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WhenFull {
    /// Stop reading from that phone until its queue is below the cap.
    Pause,
    /// Hang up on it.
    Drop,
}

/// How the loop runs.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The most bytes a phone's write queue may hold before `when_full`;
    /// None: no cap, the queue grows as long as there are replies.
    pub cap: Option<usize>,
    pub when_full: WhenFull,
    /// Ask for "room to write" on every line, all the time.
    pub always_writable: bool,
    /// The kernel's room for bytes going out, per phone (SO_SNDBUF).
    pub sndbuf: Option<usize>,
    /// Print every wake-up and what the loop did with it (`--show`).
    pub show: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            cap: None,
            when_full: WhenFull::Pause,
            always_writable: false,
            sndbuf: None,
            show: false,
        }
    }
}

/// One phone on the line, with its two buffers.
struct Phone {
    line: TcpStream,
    n: u64,
    inb: InBuf,
    out: WriteQueue,
    /// What the kernel is asked to watch this line for.
    reading: bool,
    writing: bool,
    /// The last write was told "not now": wait for room before the next.
    blocked: bool,
    messages: u64,
}

/// The loop's running totals, read once a second by the report thread.
#[derive(Default)]
struct Totals {
    wakeups: AtomicU64,
    looked: AtomicU64,
    for_writing: AtomicU64,
    nothing_to_write: AtomicU64,
    phones: AtomicU64,
    messages: AtomicU64,
    queued: AtomicU64,
    pending: AtomicU64,
    paused: AtomicU64,
    dropped: AtomicU64,
    refused: AtomicU64,
}

/// Why the loop hangs up on a phone.
enum Gone {
    HungUp,
    Broken(io::Error),
    Full(usize),
    BadMessage(String),
}

/// The event loop for whole messages.
pub fn serve_messages(
    listeners: Vec<TcpListener>,
    opts: Options,
) -> io::Result<()> {
    let mut poller = Poller::new(1024)?;
    for l in &listeners {
        l.set_nonblocking(true)?;
        poller.watch(l.as_raw_fd(), Trigger::Level)?;
    }
    let totals = Arc::new(Totals::default());
    if !opts.show {
        report_every_second(Arc::clone(&totals));
    }
    let mut phones: Vec<Option<Phone>> = Vec::new();
    let (mut buf, mut next_n) = (vec![0u8; READ_MAX], 1u64);
    let (mut wakeups, mut looked) = (0u64, 0u64);
    let (mut for_writing, mut nothing_to_write) = (0u64, 0u64);
    loop {
        let t = Instant::now();
        let lit = match poller.wait(-1) {
            Ok(lit) => lit,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        wakeups += 1;
        looked += lit as u64;
        if opts.show {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            say(&format!(
                "wake-up {wakeups}: {KERNEL} waited {ms:.3} ms, {lit} lit"
            ));
        }
        for i in 0..lit {
            let lamp = poller.lit(i);
            if let Some(l) = listeners.iter().find(|l| l.as_raw_fd() == lamp.fd)
            {
                while let Some((line, from)) = accept(l)? {
                    let p = welcome(&poller, line, from, next_n, &opts)?;
                    let at = p.line.as_raw_fd() as usize;
                    if phones.len() <= at {
                        phones.resize_with(at + 1, || None);
                    }
                    phones[at] = Some(p);
                    next_n += 1;
                    totals.phones.fetch_add(1, Relaxed);
                }
                continue;
            }
            let at = lamp.fd as usize;
            let Some(p) = phones.get_mut(at).and_then(Option::as_mut) else {
                continue;
            };
            if lamp.write {
                for_writing += 1;
                if p.out.is_empty() {
                    nothing_to_write += 1;
                }
            }
            let before = (p.out.len(), p.inb.len(), p.messages);
            let gone = serve(p, lamp, &mut buf, &opts);
            let gone = gone.or_else(|| settle(&poller, p, &opts, &totals));
            let after = (p.out.len(), p.inb.len(), p.messages);
            totals.messages.fetch_add(after.2 - before.2, Relaxed);
            if let Some(why) = gone {
                if opts.show {
                    say(&format!("  phone {}: {}", p.n, said(&why)));
                }
                match why {
                    Gone::Full(_) => totals.dropped.fetch_add(1, Relaxed),
                    Gone::BadMessage(_) => totals.refused.fetch_add(1, Relaxed),
                    _ => 0,
                };
                if !p.reading {
                    totals.paused.fetch_sub(1, Relaxed);
                }
                totals.queued.fetch_sub(before.0 as u64, Relaxed);
                totals.pending.fetch_sub(before.1 as u64, Relaxed);
                totals.phones.fetch_sub(1, Relaxed);
                phones[at] = None; // closing it takes it off the kernel's list
                continue;
            }
            totals.queued.fetch_add(after.0 as u64, Relaxed);
            totals.queued.fetch_sub(before.0 as u64, Relaxed);
            totals.pending.fetch_add(after.1 as u64, Relaxed);
            totals.pending.fetch_sub(before.1 as u64, Relaxed);
        }
        // Stored together, after the wake-up, so a report line's counts
        // agree with each other.
        totals.wakeups.store(wakeups, Relaxed);
        totals.looked.store(looked, Relaxed);
        totals.for_writing.store(for_writing, Relaxed);
        totals.nothing_to_write.store(nothing_to_write, Relaxed);
    }
}

/// A new phone: watched for reading (and, with `--always-writable`, for
/// room to write too), with the kernel's room for its replies set if asked.
fn welcome(
    poller: &Poller,
    line: TcpStream,
    from: SocketAddr,
    n: u64,
    opts: &Options,
) -> io::Result<Phone> {
    let fd = line.as_raw_fd();
    poller.watch(fd, Trigger::Level)?;
    if opts.always_writable {
        poller.change(fd, true, true)?;
    }
    let mut room = String::new();
    if let Some(bytes) = opts.sndbuf {
        sockopt::set_room(fd, Room::Out, bytes)?;
        let got = sockopt::room(fd, Room::Out)?;
        room = format!("; room for its replies: asked {bytes}, got {got}");
    }
    if opts.show {
        say(&format!(
            "  accept -> phone {n}, {from}, file descriptor {fd}{room}"
        ));
    }
    Ok(Phone {
        line,
        n,
        inb: InBuf::default(),
        out: WriteQueue::default(),
        reading: true,
        writing: opts.always_writable,
        blocked: false,
        messages: 0,
    })
}

/// One lit line: read once if it is lit for reading, take the whole
/// messages, queue their replies, and write what the kernel will take.
fn serve(
    p: &mut Phone,
    lamp: Lit,
    buf: &mut [u8],
    opts: &Options,
) -> Option<Gone> {
    if lamp.read && p.reading {
        if opts.show {
            say(&format!(
                "  lit: phone {}, file descriptor {}{}",
                p.n,
                lamp.fd,
                count(lamp.waiting, "byte", "waiting")
            ));
        }
        match p.line.read(buf) {
            Ok(0) => return Some(Gone::HungUp),
            Ok(n) => {
                p.inb.push(&buf[..n]);
                if opts.show {
                    say(&format!(
                        "  read phone {} -> {n} bytes; in its input buffer: \
                         {} bytes",
                        p.n,
                        p.inb.len()
                    ));
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {}
            Err(e) => return Some(Gone::Broken(e)),
        }
    }
    if lamp.write && !p.out.is_empty() {
        if opts.show {
            say(&format!(
                "  lit for writing: phone {}, file descriptor {}{}",
                p.n,
                lamp.fd,
                count(lamp.room, "byte", "of room")
            ));
        }
        p.blocked = false; // the kernel has room again
    }
    // Take whole messages until the queue is full or none is left, write
    // until "not now", and again. It ends with the queue full, or with no
    // whole message left in the input buffer: so a phone that is read
    // again has less than one message waiting in it.
    loop {
        if let Err(e) = take(p, opts) {
            return Some(e);
        }
        if p.blocked || p.out.is_empty() {
            break;
        }
        if let Err(e) = flush(p, opts) {
            return Some(Gone::Broken(e));
        }
    }
    debug_assert!(
        full(p, opts) || p.inb.next_size().is_none_or(|n| p.inb.len() < n)
    );
    if opts.show && !p.inb.is_empty() && !full(p, opts) {
        let of = match p.inb.next_size() {
            Some(size) => format!("{} of {size}", p.inb.len()),
            None => format!("{} of the 4-byte length", p.inb.len()),
        };
        say(&format!(
            "  message {} from phone {}: {of} bytes here, waiting for the \
             rest",
            p.messages + 1,
            p.n
        ));
    }
    None
}

/// Takes the whole messages out of the input buffer and queues a reply to
/// each (the same message, framed), while the queue is below the cap.
fn take(p: &mut Phone, opts: &Options) -> Result<(), Gone> {
    while !full(p, opts) {
        match p.inb.take_message() {
            Ok(Some(body)) => {
                p.messages += 1;
                if opts.show {
                    say(&format!(
                        "  message {} from phone {}: {} bytes, whole; reply \
                         queued",
                        p.messages,
                        p.n,
                        body.len()
                    ));
                }
                p.out.push(frame(&body));
            }
            Ok(None) => break, // the rest of it has not come in yet
            Err(e) => return Err(Gone::BadMessage(e.to_string())),
        }
    }
    Ok(())
}

/// Writes from the front of the queue until it is empty or the kernel says
/// "not now".
fn flush(p: &mut Phone, opts: &Options) -> io::Result<()> {
    let did = p.out.write_to(&mut p.line)?;
    p.blocked = did.not_now;
    if opts.show {
        for n in &did.writes {
            say(&format!("  write phone {} -> {n} bytes", p.n));
        }
        if did.not_now {
            say(&format!(
                "  write phone {} -> not now; {} bytes queued",
                p.n,
                p.out.len()
            ));
        }
    }
    Ok(())
}

fn full(p: &Phone, opts: &Options) -> bool {
    opts.cap.is_some_and(|cap| p.out.len() >= cap)
}

/// After serving a phone: ask the kernel for room to write only while its
/// queue is not empty; stop reading from it while its queue is full (or
/// hang up on it).
fn settle(
    poller: &Poller,
    p: &mut Phone,
    opts: &Options,
    totals: &Totals,
) -> Option<Gone> {
    if full(p, opts) && opts.when_full == WhenFull::Drop {
        return Some(Gone::Full(p.out.len()));
    }
    let read = !full(p, opts);
    let write = opts.always_writable || !p.out.is_empty();
    if (read, write) == (p.reading, p.writing) {
        return None;
    }
    if let Err(e) = poller.change(p.line.as_raw_fd(), read, write) {
        return Some(Gone::Broken(e));
    }
    if opts.show {
        let mut what = Vec::new();
        if write != p.writing {
            what.push(if write {
                "asking for room to write"
            } else {
                "queue empty: no longer asking for room to write"
            });
        }
        if read != p.reading {
            what.push(if read {
                "queue below the cap: reading again"
            } else {
                "queue full: no longer reading"
            });
        }
        say(&format!("  phone {}: {}", p.n, what.join("; ")));
    }
    if read != p.reading {
        if read {
            totals.paused.fetch_sub(1, Relaxed);
        } else {
            totals.paused.fetch_add(1, Relaxed);
        }
    }
    (p.reading, p.writing) = (read, write);
    None
}

fn said(why: &Gone) -> String {
    match why {
        Gone::HungUp => "read -> 0: hung up".into(),
        Gone::Broken(e) => format!("{e}: hung up"),
        Gone::Full(n) => format!("queue full at {n} bytes: hanging up"),
        Gone::BadMessage(e) => format!("{e}: hanging up"),
    }
}

/// ", 92 bytes waiting", ", 8192 bytes of room" (kqueue says; epoll not).
fn count(n: Option<usize>, what: &str, how: &str) -> String {
    match n {
        Some(n) => {
            format!(", {n} {what}{} {how}", if n == 1 { "" } else { "s" })
        }
        None => String::new(),
    }
}

/// Once a second: phones, wake-ups, lines handed back (and how many of
/// them for room to write, with nothing to write), whole messages, the
/// bytes in the queues and the input buffers, the server's own memory
/// (as `ps` would print it), and its CPU time as a share of one core.
fn report_every_second(t: Arc<Totals>) {
    thread::spawn(move || {
        let zero = (Duration::ZERO, Duration::ZERO);
        let mut at = Instant::now();
        let read = |t: &Totals| {
            [
                t.wakeups.load(Relaxed),
                t.looked.load(Relaxed),
                t.for_writing.load(Relaxed),
                t.nothing_to_write.load(Relaxed),
                t.messages.load(Relaxed),
            ]
        };
        let mut last = (read(&t), own_cpu().unwrap_or(zero));
        loop {
            thread::sleep(Duration::from_secs(1));
            let now = (read(&t), own_cpu().unwrap_or(zero));
            let secs = at.elapsed().as_secs_f64();
            at = Instant::now();
            let per = |k: usize| ((now.0[k] - last.0[k]) as f64 / secs).round();
            let pct = |a: Duration, b: Duration| {
                (a.as_secs_f64() - b.as_secs_f64()) / secs * 100.0
            };
            let (user, system) =
                (pct(now.1.0, last.1.0), pct(now.1.1, last.1.1));
            let rss = resident_kib().unwrap_or(0);
            say(&format!(
                "phones on the line: {}, threads: 2; a second: {} wake-ups, \
                 {} lines looked at ({} for writing, {} with nothing to \
                 write), {} messages; queued {} bytes, {} in input buffers, \
                 {} phones not read; resident {rss} KiB; CPU {:.2}% of one \
                 core (kernel {:.2}%, mela {:.2}%)",
                t.phones.load(Relaxed),
                per(0),
                per(1),
                per(2),
                per(3),
                per(4),
                t.queued.load(Relaxed),
                t.pending.load(Relaxed),
                t.paused.load(Relaxed),
                user + system,
                system,
                user
            ));
            let gone = (t.dropped.load(Relaxed), t.refused.load(Relaxed));
            if gone.0 > 0 {
                say(&format!("phones hung up on, queue full: {}", gone.0));
            }
            if gone.1 > 0 {
                say(&format!("phones hung up on, bad message: {}", gone.1));
            }
            last = now;
        }
    });
}

// --- Chetan's phone on the weak network: `mela weak` ---

/// How Chetan's phone behaves.
#[derive(Clone, Copy, Debug)]
pub struct Weak {
    /// Send in pieces of this many bytes...
    pub piece: usize,
    /// ...this many ms apart.
    pub gap_ms: u64,
    /// Read at most this many bytes at a time...
    pub read: usize,
    /// ...this many ms apart.
    pub read_gap_ms: u64,
}

/// The phone at ghat 9 in slow motion: Gudiya's announcement and her photo,
/// two messages, sent in pieces; then the replies, read slowly. Prints each
/// step with its time and returns the bytes that came back.
pub fn weak_once(to: SocketAddr, w: Weak) -> io::Result<usize> {
    let start = Instant::now();
    let mut phone = TcpStream::connect(to)?;
    let me = phone.local_addr()?;
    let step = |what: String| {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("phone {me}: {what} at {ms:.1} ms");
    };
    let mut wire = frame(GUDIYA.as_bytes());
    wire.extend(frame(&photo()));
    step(format!(
        "connected; sending 2 messages, {} + {} = {} bytes, in pieces of {}",
        GUDIYA.len() + 4,
        wire.len() - GUDIYA.len() - 4,
        wire.len(),
        w.piece
    ));
    for piece in wire.chunks(w.piece) {
        phone.write_all(piece)?;
        step(format!("sent {} bytes", piece.len()));
        thread::sleep(Duration::from_millis(w.gap_ms));
    }
    let mut back = vec![0u8; wire.len()];
    let mut got = 0;
    phone.set_read_timeout(Some(Duration::from_secs(10)))?;
    while got < back.len() {
        thread::sleep(Duration::from_millis(w.read_gap_ms));
        let end = (got + w.read).min(back.len());
        match phone.read(&mut back[got..end]) {
            Ok(0) => break,
            Ok(n) => {
                got += n;
                step(format!("read {n} bytes, {got} of {} back", wire.len()));
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => {
                step(format!("{e}"));
                break;
            }
        }
    }
    if back[..got] != wire[..got] {
        return Err(io::Error::other("the reply differs from what was sent"));
    }
    if got == wire.len() {
        step("both messages came back whole".into());
    }
    Ok(got)
}

/// Chetan's slow reader: sends Gudiya's photo, framed, one every `gap_ms`
/// for `secs` seconds (later, if the line is full), while reading the
/// replies slowly; one line a second. Returns (photos sent, bytes back).
pub fn weak_for(to: SocketAddr, w: Weak, secs: u64) -> io::Result<(u64, u64)> {
    let mut phone = TcpStream::connect(to)?;
    let me = phone.local_addr()?;
    let photo = frame(&photo());
    let size = photo.len() as u64;
    let sent = Arc::new(AtomicU64::new(0));
    let stuck_ns = Arc::new(AtomicU64::new(0)); // the longest single send
    let stop = Instant::now() + Duration::from_secs(secs);
    let mut writer = phone.try_clone()?;
    let (s, k, gap) = (Arc::clone(&sent), Arc::clone(&stuck_ns), w.gap_ms);
    let sender = thread::spawn(move || -> io::Result<()> {
        let (begin, every) = (Instant::now(), Duration::from_millis(gap));
        for n in 0u32.. {
            // Photo n is due n × `gap` ms from the start (at once if late).
            if let Some(rest) = (every * n).checked_sub(begin.elapsed()) {
                thread::sleep(rest);
            }
            if Instant::now() >= stop {
                break;
            }
            let t = Instant::now();
            writer.write_all(&photo)?; // waits while the line is full
            k.fetch_max(t.elapsed().as_nanos() as u64, Relaxed);
            s.fetch_add(1, Relaxed);
        }
        Ok(())
    });
    phone.set_read_timeout(Some(Duration::from_millis(200)))?;
    let mut buf = vec![0u8; w.read.max(1)];
    let (mut back, mut first_error) = (0u64, None);
    let start = Instant::now();
    let mut next = 1;
    while Instant::now() < stop {
        thread::sleep(Duration::from_millis(w.read_gap_ms));
        match phone.read(&mut buf) {
            Ok(0) => {
                first_error = Some("the server hung up".to_string());
                break;
            }
            Ok(n) => back += n as u64,
            Err(e) if is_timeout(&e) => {}
            Err(e) => {
                first_error = Some(e.to_string());
                break;
            }
        }
        if start.elapsed() >= Duration::from_secs(next) {
            let n = sent.load(Relaxed);
            println!(
                "phone {me}: {next} s: sent {n} photos ({} bytes), {back} \
                 bytes back; the longest send waited {:.0} ms",
                n * size,
                stuck_ns.load(Relaxed) as f64 / 1e6
            );
            next += 1;
        }
    }
    let n = sent.load(Relaxed);
    // Hang up both ways, so a send that waits for room ends too.
    let _ = phone.shutdown(std::net::Shutdown::Both);
    let _ = sender.join();
    if let Some(e) = first_error {
        println!(
            "phone {me}: {e}, after {n} photos sent and {back} bytes back"
        );
    }
    println!(
        "phone {me}: sent {n} photos, {} bytes; {back} bytes back, {:.1} \
         photos",
        n * size,
        back as f64 / size as f64
    );
    Ok((n, back))
}

fn is_timeout(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{call, load_across};

    fn start(opts: Options) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        thread::spawn(move || serve_messages(vec![l], opts));
        a
    }

    fn quick() -> Weak {
        Weak {
            piece: 10_000,
            gap_ms: 5,
            read: 64 * 1024,
            read_gap_ms: 0,
        }
    }

    #[test]
    fn whole_messages_come_back_from_pieces() {
        let a = start(Options::default());
        assert_eq!(weak_once(a, quick()).unwrap(), 92 + 30_724);
    }

    #[test]
    fn many_phones_framed() {
        let a = start(Options::default());
        let line = frame(GUDIYA.as_bytes());
        let (count, _held) = load_across(&[a], 50, &line);
        assert_eq!((count.connected, count.replied), (50, 50));
        let _p = call(a, &line, Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn a_slow_reader_is_paused_not_hung_up_on() {
        let a = start(Options {
            cap: Some(65_536),
            sndbuf: Some(8192),
            ..Options::default()
        });
        let w = Weak {
            read: 4096,
            read_gap_ms: 1,
            ..quick()
        };
        // weak_for checks nothing itself; a reset would end it early.
        let (sent, back) = weak_for(a, w, 1).unwrap();
        assert!(sent > 0 && back > 0);
    }

    #[test]
    fn a_bad_length_is_hung_up_on() {
        let a = start(Options::default());
        // Unframed, "Gudi" reads as a length of about 1.2 billion bytes.
        let r = call(a, GUDIYA.as_bytes(), Duration::from_secs(5));
        assert!(r.is_err());
    }
}
