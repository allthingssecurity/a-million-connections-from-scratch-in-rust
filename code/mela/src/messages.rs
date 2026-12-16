//! Chapter 5: the event loop for whole messages. Every phone gets an input
//! buffer, which keeps the pieces of a message until all of it is in, and a
//! write queue, which keeps the part of a reply the kernel has not taken.
//! The loop asks the kernel for "room to write" only while a queue is not
//! empty, and a queue can be capped: when it is full, the loop stops
//! reading from that phone (or hangs up on it).
//!
//! Also here: Chetan's phone on the weak network (`mela weak`), which
//! sends in pieces and reads slowly, to make all of this happen on demand.
//!
//! Chapter 6 adds timers: with `idle`, every phone has a quiet timer, set
//! when it connects and set again whenever bytes move on its line; a phone
//! whose timer fires has said nothing, and taken nothing, for that long,
//! and is hung up on. The loop's wait lasts until the nearest timer is
//! due. Also here: the desk's announcement with a retry timer
//! (`call_with_retry`), and, for the chapter's last wall, `register`: a
//! line on disk for every message, written from inside the loop.
//!
//! Chapter 7 moves that work to the back room (`pool.rs`): with
//! `back_room`, a message that needs the disk (or, with `hash`, a few
//! milliseconds of a core) becomes a job for a worker thread, and its reply
//! is queued when the worker's result comes back, after a wake-up
//! (`waker.rs`). Replies still leave in the order their messages came, a
//! result for a phone that has hung up is dropped, and with `jobs_max` a
//! full queue stops the loop reading new messages (chapter 5's pause).
//! An empty message (a ping) needs no job and is answered at once.

use crate::buffer::{InBuf, WriteQueue, frame};
use crate::echo::{GUDIYA, photo, say};
use crate::poller::{KERNEL, Lit, Poller, Trigger};
use crate::pool::{self, Done, Job, Outcome, Pool, Tag, Workers};
use crate::readiness::accept;
use crate::sys::cpu::own_cpu;
use crate::sys::memory::resident_kib;
use crate::sys::sockopt::{self, Room};
use crate::timer::{Clock, Handle, Heap, Kind, Ms, Timers};
use crate::waker::{How, WakeUp};
use std::collections::BTreeMap;
use std::fs::File;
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
#[derive(Clone, Debug)]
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
    /// Chapter 6: hang up on a phone after this many ms with no bytes
    /// moving on its line, either way (`--idle SECONDS`).
    pub idle: Option<Ms>,
    /// Chapter 6: which structure keeps the timers (`--timers`).
    pub timers: Kind,
    /// Chapter 6: append every whole message to this file and wait until
    /// it is on the disk, inside the loop (`--register FILE`).
    pub register: Option<std::path::PathBuf>,
    /// Chapter 7: a few milliseconds of a core for every message: its
    /// fingerprint, hashed `pool::HASH_ROUNDS` times (`--hash`).
    pub hash: bool,
    /// Chapter 7: who does the jobs. None: the loop itself, as in chapter
    /// 6; or the back room (`--workers N`, Karan's `--thread-per-job`).
    pub back_room: Option<Workers>,
    /// Chapter 7: how a worker wakes the loop (`--wake`).
    pub wake: How,
    /// Chapter 7: at most this many jobs waiting in the back room's
    /// queue; then the loop stops reading new messages (`--jobs-max N`).
    pub jobs_max: Option<usize>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            cap: None,
            when_full: WhenFull::Pause,
            always_writable: false,
            sndbuf: None,
            show: false,
            idle: None,
            timers: Kind::Wheel,
            register: None,
            hash: false,
            back_room: None,
            wake: How::best(),
            jobs_max: None,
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
    /// Chapter 6: bytes read and written so far, and the quiet timer.
    moved: u64,
    timer: Option<Handle>,
    /// When bytes last moved on the line (the loop's clock).
    since: Ms,
    /// Chapter 7: the next message's number, and the number of the next
    /// reply to send: replies leave in the order their messages came.
    seq_next: u64,
    seq_out: u64,
    /// Replies whose turn has not come (a later message's job finished
    /// first), by message number.
    early: BTreeMap<u64, Vec<u8>>,
    /// Jobs of this phone's in the back room now.
    in_back_room: usize,
    /// Not read while the back room's queue is full.
    held_back: bool,
}

impl Phone {
    /// Message `seq`'s reply is ready: queue it, and every reply after it
    /// that was ready early, in order. Returns how many went out early.
    fn ready(&mut self, seq: u64, reply: Vec<u8>, show: bool) {
        self.early.insert(seq, reply);
        if show && seq != self.seq_out {
            say(&format!(
                "  phone {}: reply to message {} kept back: message {} is \
                 still in the back room",
                self.n,
                seq + 1,
                self.seq_out + 1
            ));
        }
        while let Some(r) = self.early.remove(&self.seq_out) {
            self.out.push(r);
            self.seq_out += 1;
        }
    }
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
    /// Chapter 6: timers held, phones hung up on for silence, and how late
    /// their timers fired, in µs (the sum, and the most).
    timers: AtomicU64,
    silent: AtomicU64,
    late_us: AtomicU64,
    latest_us: AtomicU64,
    idle_ms: AtomicU64,
    /// Chapter 7: the server's threads; the back room's queue, jobs being
    /// done, jobs done, results for phones that had hung up, wake-ups
    /// from the back room; whether there is a back room at all.
    threads: AtomicU64,
    jobs_queued: AtomicU64,
    jobs_running: AtomicU64,
    jobs_done: AtomicU64,
    orphans: AtomicU64,
    back_wakes: AtomicU64,
    back_room: AtomicU64,
}

/// Chapter 7: what a message needs done before its reply, and who does it.
struct BackRoom {
    register: Option<Arc<File>>,
    hash: bool,
    pool: Option<Pool>,
    wake: Option<Arc<WakeUp>>,
    jobs_max: Option<usize>,
}

impl BackRoom {
    /// Whether a message (not empty) needs a job at all.
    fn has_work(&self) -> bool {
        self.register.is_some() || self.hash
    }

    /// The job for one message: its line in the register, on the disk, or
    /// its fingerprint; either way the reply is the message itself.
    fn work(&self, body: Vec<u8>) -> Box<dyn FnOnce() -> Outcome + Send> {
        let register = self.register.clone();
        let hash = self.hash;
        Box::new(move || {
            if let Some(file) = register {
                pool::register_line(&file, &body)?;
            }
            if hash {
                std::hint::black_box(pool::fingerprint(
                    &body,
                    pool::HASH_ROUNDS,
                ));
            }
            Ok(body)
        })
    }

    /// The queue is at `jobs_max`: take no more messages for now.
    fn full(&self) -> bool {
        match (&self.pool, self.jobs_max) {
            (Some(pool), Some(max)) => pool.queued() >= max,
            _ => false,
        }
    }
}

/// Why the loop hangs up on a phone.
enum Gone {
    HungUp,
    Broken(io::Error),
    Full(usize),
    BadMessage(String),
    /// Nothing moved for this many ms; the timer fired this late.
    Silent(f64, f64),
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
    totals.idle_ms.store(opts.idle.unwrap_or(0), Relaxed);
    let register = match &opts.register {
        Some(path) => Some(Arc::new(
            File::options().create(true).append(true).open(path)?,
        )),
        None => None,
    };
    // Chapter 7: the back room, and its line to the loop.
    let (pool, wake) = match opts.back_room {
        Some(workers) => {
            let wake = Arc::new(WakeUp::new(&mut poller, opts.wake)?);
            let pool = Pool::new(workers, Arc::clone(&wake), opts.show);
            (Some(pool), Some(wake))
        }
        None => (None, None),
    };
    let room = BackRoom {
        register,
        hash: opts.hash,
        pool,
        wake,
        jobs_max: opts.jobs_max,
    };
    totals.back_room.store(room.pool.is_some() as u64, Relaxed);
    totals.threads.store(
        2 + room.pool.as_ref().map_or(0, |p| p.threads().0) as u64,
        Relaxed,
    );
    if !opts.show {
        report_every_second(Arc::clone(&totals));
    }
    let mut phones: Vec<Option<Phone>> = Vec::new();
    let (mut buf, mut next_n) = (vec![0u8; READ_MAX], 1u64);
    let (mut wakeups, mut looked) = (0u64, 0u64);
    let (mut for_writing, mut nothing_to_write) = (0u64, 0u64);
    let (clock, mut timers) = (Clock::start(), opts.timers.make());
    let (mut fired, mut done, mut held) = (Vec::new(), Vec::new(), Vec::new());
    loop {
        // Sleep until a line is lit, or until the nearest timer is due.
        let timeout = clock.timeout(timers.next_due());
        let t = Instant::now();
        let lit = match poller.wait(timeout) {
            Ok(lit) => lit,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        wakeups += 1;
        looked += lit as u64;
        if opts.show {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            let until = match timeout {
                -1 => String::new(),
                t => format!(" (timeout {t} ms)"),
            };
            say(&format!(
                "wake-up {wakeups}: {KERNEL} waited {ms:.3} ms{until}, {lit} \
                 lit"
            ));
        }
        // Then the timers that are due: phones that said nothing.
        let now = clock.now();
        fired.clear();
        let moved = timers.fire(now, &mut fired);
        if opts.show && moved > 0 {
            say(&format!(
                "  timers: none due; the wheel moved {moved} down a level"
            ));
        }
        for &what in &fired {
            let (at, n) = ((what & 0xffff_ffff) as usize, what >> 32);
            let Some(p) = phones.get_mut(at).and_then(Option::as_mut) else {
                continue;
            };
            if p.n != n {
                continue; // a timer left by a phone that has gone
            }
            let due = p.timer.take().map_or(0, |h| h.due());
            let at_f = clock.now_f();
            let (quiet, late) = (at_f - p.since as f64, at_f - due as f64);
            totals.late_us.fetch_add((late * 1000.0) as u64, Relaxed);
            totals.latest_us.fetch_max((late * 1000.0) as u64, Relaxed);
            totals.silent.fetch_add(1, Relaxed);
            let p = phones[at].take().expect("there");
            let held = (p.out.len(), p.inb.len());
            hang_up(p, Gone::Silent(quiet, late), held, &opts, &totals);
        }
        let mut ctx = Ctx {
            poller: &poller,
            buf: &mut buf,
            opts: &opts,
            room: &room,
            timers: timers.as_mut(),
            totals: &totals,
            now,
        };
        for i in 0..lit {
            let lamp = ctx.poller.lit(i);
            if lamp.wake {
                // Chapter 7: the back room has results.
                back_from_the_room(&mut phones, &mut done, &mut held, &mut ctx);
                continue;
            }
            if let Some(l) = listeners.iter().find(|l| l.as_raw_fd() == lamp.fd)
            {
                while let Some((line, from)) = accept(l)? {
                    let mut p = welcome(ctx.poller, line, from, next_n, &opts)?;
                    let at = p.line.as_raw_fd() as usize;
                    if phones.len() <= at {
                        phones.resize_with(at + 1, || None);
                    }
                    p.since = now;
                    set_quiet_timer(&mut p, ctx.timers, now, &opts);
                    phones[at] = Some(p);
                    next_n += 1;
                    totals.phones.fetch_add(1, Relaxed);
                }
                continue;
            }
            if lamp.write {
                for_writing += 1;
                if phones
                    .get(lamp.fd as usize)
                    .and_then(Option::as_ref)
                    .is_some_and(|p| p.out.is_empty())
                {
                    nothing_to_write += 1;
                }
            }
            tend(&mut phones, lamp.fd as usize, lamp, &mut held, &mut ctx);
        }
        totals.timers.store(timers.len() as u64, Relaxed);
        if let Some(pool) = &room.pool {
            totals.jobs_queued.store(pool.queued() as u64, Relaxed);
            totals.jobs_running.store(pool.running() as u64, Relaxed);
            totals.threads.store(2 + pool.threads().0 as u64, Relaxed);
        }
        // Stored together, after the wake-up, so a report line's counts
        // agree with each other.
        totals.wakeups.store(wakeups, Relaxed);
        totals.looked.store(looked, Relaxed);
        totals.for_writing.store(for_writing, Relaxed);
        totals.nothing_to_write.store(nothing_to_write, Relaxed);
    }
}

/// What serving one phone needs from the loop.
struct Ctx<'a> {
    poller: &'a Poller,
    buf: &'a mut [u8],
    opts: &'a Options,
    room: &'a BackRoom,
    timers: &'a mut dyn Timers,
    totals: &'a Totals,
    now: Ms,
}

/// One phone whose line is lit (or, after a wake-up from the back room,
/// one with replies ready): read, take whole messages, write, settle what
/// the kernel watches it for, and hang up if it has gone.
fn tend(
    phones: &mut [Option<Phone>],
    at: usize,
    lamp: Lit,
    held: &mut Vec<usize>,
    c: &mut Ctx,
) {
    let Some(p) = phones.get_mut(at).and_then(Option::as_mut) else {
        return;
    };
    let before = (p.out.len(), p.inb.len(), p.messages, p.moved);
    let was_held = p.held_back;
    let gone = serve(p, lamp, c.buf, c.opts, c.room);
    let gone = gone.or_else(|| settle(c.poller, p, c.opts, c.totals));
    let after = (p.out.len(), p.inb.len(), p.messages, p.moved);
    c.totals.messages.fetch_add(after.2 - before.2, Relaxed);
    if p.held_back && !was_held {
        held.push(at);
    }
    if let Some(why) = gone {
        if let Some(h) = p.timer.take() {
            c.timers.cancel(h);
        }
        let p = phones[at].take().expect("there");
        hang_up(p, why, (before.0, before.1), c.opts, c.totals);
        return;
    }
    if after.3 != before.3 {
        // Bytes moved: the phone is not silent. Set its timer again.
        p.since = c.now;
        set_quiet_timer(p, c.timers, c.now, c.opts);
    }
    c.totals.queued.fetch_add(after.0 as u64, Relaxed);
    c.totals.queued.fetch_sub(before.0 as u64, Relaxed);
    c.totals.pending.fetch_add(after.1 as u64, Relaxed);
    c.totals.pending.fetch_sub(before.1 as u64, Relaxed);
}

/// Chapter 7: the back room's line is lit. Empty it, take every finished
/// job, give each reply to its phone (if the phone is still there, and is
/// the same phone), write them, and read again from phones held back while
/// the queue was full.
fn back_from_the_room(
    phones: &mut [Option<Phone>],
    done: &mut Vec<Done>,
    held: &mut Vec<usize>,
    c: &mut Ctx,
) {
    let (Some(pool), Some(wake)) = (&c.room.pool, &c.room.wake) else {
        return;
    };
    let _ = wake.clear();
    c.totals.back_wakes.fetch_add(1, Relaxed);
    pool.take_done(done);
    if c.opts.show {
        say(&format!(
            "  the back room's line is lit ({}): {} result{} back",
            wake.how().name(),
            done.len(),
            if done.len() == 1 { "" } else { "s" }
        ));
    }
    let mut touched = Vec::new();
    for d in done.drain(..) {
        c.totals.jobs_done.fetch_add(1, Relaxed);
        let (at, n) = ((d.tag.phone & 0xffff_ffff) as usize, d.tag.phone >> 32);
        let p = match phones.get_mut(at).and_then(Option::as_mut) {
            Some(p) if p.n == n => p,
            _ => {
                // The phone hung up while its job was in the back room (and
                // its descriptor may be another phone's by now).
                c.totals.orphans.fetch_add(1, Relaxed);
                if c.opts.show {
                    let now = match phones.get(at).and_then(Option::as_ref) {
                        Some(other) => format!(
                            " (file descriptor {at} is phone {}'s now)",
                            other.n
                        ),
                        None => String::new(),
                    };
                    say(&format!(
                        "  the job for message {} of phone {n} is done, but \
                         phone {n} has hung up{now}: result dropped",
                        d.tag.seq + 1
                    ));
                }
                continue;
            }
        };
        p.in_back_room -= 1;
        match d.outcome {
            Ok(body) => {
                if c.opts.show {
                    say(&format!(
                        "  phone {}: message {} back from the back room \
                         (waited {:.3} ms, took {:.3} ms)",
                        p.n,
                        d.tag.seq + 1,
                        d.waited.as_secs_f64() * 1000.0,
                        d.took.as_secs_f64() * 1000.0
                    ));
                }
                let before = p.out.len() as u64;
                p.ready(d.tag.seq, frame(&body), c.opts.show);
                // Bytes queued here, outside `tend`: count them as it does.
                c.totals
                    .queued
                    .fetch_add(p.out.len() as u64 - before, Relaxed);
            }
            Err(e) => {
                // As in chapter 6, a failed write hangs the phone up: shut
                // the line, and the next read finds it gone.
                say(&format!("  phone {}: job failed: {e}; hanging up", p.n));
                let _ = p.line.shutdown(std::net::Shutdown::Both);
            }
        }
        touched.push(at);
    }
    if !c.room.full() {
        for at in held.drain(..) {
            if let Some(p) = phones.get_mut(at).and_then(Option::as_mut) {
                p.held_back = false;
            }
            touched.push(at);
        }
    }
    touched.sort_unstable();
    touched.dedup();
    for at in touched {
        let nothing = Lit {
            fd: at as i32,
            waiting: None,
            read: false,
            write: false,
            room: None,
            wake: false,
        };
        tend(phones, at, nothing, held, c);
    }
}

/// Chapter 6: the phone's quiet timer, set again from `now`: the old one
/// is cancelled and a new one added, due `idle` ms from now. Its `what`
/// is the phone's file descriptor and number, so a timer left over from a
/// phone that has gone never hangs up the next phone on that descriptor.
fn set_quiet_timer(
    p: &mut Phone,
    timers: &mut dyn Timers,
    now: Ms,
    opts: &Options,
) {
    let Some(idle) = opts.idle else { return };
    if let Some(h) = p.timer.take() {
        timers.cancel(h);
    }
    let what = p.n << 32 | p.line.as_raw_fd() as u64;
    p.timer = Some(timers.add(now + idle, what));
    if opts.show {
        say(&format!(
            "  phone {}: quiet timer set, due in {idle} ms",
            p.n
        ));
    }
}

/// Hangs up on a phone (dropping it closes its socket, which takes it off
/// the kernel's list) and counts why. `held`: the bytes the totals hold
/// for its queue and its input buffer.
fn hang_up(
    p: Phone,
    why: Gone,
    held: (usize, usize),
    opts: &Options,
    totals: &Totals,
) {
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
    totals.queued.fetch_sub(held.0 as u64, Relaxed);
    totals.pending.fetch_sub(held.1 as u64, Relaxed);
    totals.phones.fetch_sub(1, Relaxed);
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
        moved: 0,
        timer: None,
        since: 0,
        seq_next: 0,
        seq_out: 0,
        early: BTreeMap::new(),
        in_back_room: 0,
        held_back: false,
    })
}

/// One lit line: read once if it is lit for reading, take the whole
/// messages, queue their replies, and write what the kernel will take.
fn serve(
    p: &mut Phone,
    lamp: Lit,
    buf: &mut [u8],
    opts: &Options,
    room: &BackRoom,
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
                p.moved += n as u64;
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
        if let Err(e) = take(p, opts, room) {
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
        full(p, opts)
            || p.held_back
            || p.inb.next_size().is_none_or(|n| p.inb.len() < n)
    );
    if opts.show && !p.inb.is_empty() && !full(p, opts) && !p.held_back {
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
/// Chapter 7: a message that needs a job is done here, in the loop (as in
/// chapter 6), or handed to the back room; its reply comes later.
fn take(p: &mut Phone, opts: &Options, room: &BackRoom) -> Result<(), Gone> {
    while !full(p, opts) {
        if room.full() {
            // The back room's queue is full: leave the messages where they
            // are, and stop reading this phone until there is room.
            p.held_back = true;
            break;
        }
        match p.inb.take_message() {
            Ok(Some(body)) => {
                p.messages += 1;
                let seq = p.seq_next;
                p.seq_next += 1;
                let size = body.len();
                let what = p.n << 32 | p.line.as_raw_fd() as u64;
                match &room.pool {
                    Some(pool) if size > 0 && room.has_work() => {
                        let job = Job {
                            tag: Tag { phone: what, seq },
                            work: room.work(body),
                        };
                        if let Err(e) = pool.submit(job) {
                            say(&format!("  phone {}: no thread: {e}", p.n));
                            return Err(Gone::Broken(e));
                        }
                        p.in_back_room += 1;
                        if opts.show {
                            say(&format!(
                                "  message {} from phone {}: {size} bytes, \
                                 whole; handed to the back room (queue: {})",
                                p.messages,
                                p.n,
                                pool.queued()
                            ));
                        }
                        continue;
                    }
                    _ => {}
                }
                let body = if size > 0 && room.has_work() {
                    // The desk's register (or the hash), in the loop: the
                    // whole loop waits for the disk with it.
                    room.work(body)().map_err(Gone::Broken)?
                } else {
                    body
                };
                if opts.show {
                    say(&format!(
                        "  message {} from phone {}: {size} bytes, whole; reply \
                         queued",
                        p.messages, p.n
                    ));
                }
                p.ready(seq, frame(&body), opts.show);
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
    p.moved += did.writes.iter().sum::<usize>() as u64;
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
    let read = !full(p, opts) && !p.held_back;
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
            what.push(match (read, p.held_back) {
                (true, _) => "reading again",
                (false, true) => "the back room is full: no longer reading",
                (false, false) => "queue full: no longer reading",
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
        Gone::Silent(ms, late) => format!(
            "nothing moved for {ms:.3} ms: the quiet timer fired, {late:.3} \
             ms after it was due: hanging up"
        ),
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
                "phones on the line: {}, threads: {}; a second: {} wake-ups, \
                 {} lines looked at ({} for writing, {} with nothing to \
                 write), {} messages; queued {} bytes, {} in input buffers, \
                 {} phones not read; resident {rss} KiB; CPU {:.2}% of one \
                 core (kernel {:.2}%, mela {:.2}%)",
                t.phones.load(Relaxed),
                t.threads.load(Relaxed).max(2),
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
            let silent = t.silent.load(Relaxed);
            if t.idle_ms.load(Relaxed) > 0 {
                say(&format!(
                    "timers: {} held; phones hung up on, silent for {} ms: \
                     {silent}{}",
                    t.timers.load(Relaxed),
                    t.idle_ms.load(Relaxed),
                    if silent == 0 {
                        String::new()
                    } else {
                        format!(
                            " (the timers fired late by {:.3} ms on average, \
                             at most {:.3} ms)",
                            t.late_us.load(Relaxed) as f64
                                / silent as f64
                                / 1e3,
                            t.latest_us.load(Relaxed) as f64 / 1e3
                        )
                    }
                ));
            }
            if t.back_room.load(Relaxed) > 0 {
                say(&format!(
                    "back room: {} jobs waiting, {} being done, {} done in \
                     all ({} for phones that had hung up); {} wake-ups from \
                     it in all",
                    t.jobs_queued.load(Relaxed),
                    t.jobs_running.load(Relaxed),
                    t.jobs_done.load(Relaxed),
                    t.orphans.load(Relaxed),
                    t.back_wakes.load(Relaxed)
                ));
            }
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

// --- the desk's announcement, with a retry timer: `mela call --retry` ---

/// The desk sends `line` (framed) and sets a retry timer. The reply
/// cancels it; if the timer fires first, the desk sends the line again and
/// sets the timer for twice as long, up to `tries` sends. Then it listens
/// for `linger` ms more and counts the replies to the extra copies. Prints
/// each step with its time; returns how many copies it sent.
pub fn call_with_retry(
    to: SocketAddr,
    line: &[u8],
    first_ms: Ms,
    tries: u32,
    linger: Ms,
) -> io::Result<u32> {
    let clock = Clock::start();
    let mut desk = TcpStream::connect(to)?;
    desk.set_nonblocking(true)?;
    let me = desk.local_addr()?;
    let step = |what: String| {
        println!("desk {me}: {:.1} ms: {what}", clock.now_f());
    };
    let mut poller = Poller::new(4)?;
    poller.watch(desk.as_raw_fd(), Trigger::Level)?;
    let mut timers = Heap::default();
    let framed = frame(line);
    let (mut sent, mut wait, mut replies) = (1u32, first_ms, 0u32);
    send_all(&mut desk, &framed)?;
    let mut retry = Some(timers.add(clock.now() + wait, 0));
    step(format!(
        "sent the announcement, {} bytes (copy 1); retry timer due in \
         {wait} ms",
        framed.len()
    ));
    let mut stop_at = None;
    let (mut inb, mut buf, mut fired) = (InBuf::default(), [0u8; 4096], vec![]);
    loop {
        let next = match stop_at {
            Some(at) => Some(at),
            None => timers.next_due(),
        };
        let lit = poller.wait(clock.timeout(next))?;
        let now = clock.now();
        fired.clear();
        timers.fire(now, &mut fired);
        if !fired.is_empty() {
            if sent == tries {
                step(format!("no reply after {sent} copies: giving up"));
                return Err(io::Error::other("no reply"));
            }
            send_all(&mut desk, &framed)?;
            (sent, wait) = (sent + 1, wait * 2);
            retry = Some(timers.add(now + wait, 0));
            step(format!(
                "no reply: the retry timer fired; sent it again (copy \
                 {sent}); retry timer due in {wait} ms"
            ));
        }
        if lit > 0 {
            match desk.read(&mut buf) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => inb.push(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            while let Some(body) = inb
                .take_message()
                .map_err(|e| io::Error::other(e.to_string()))?
            {
                replies += 1;
                if body != line {
                    return Err(io::Error::other("a reply differs"));
                }
                if let Some(h) = retry.take() {
                    timers.cancel(h);
                    step(format!(
                        "reply, {} bytes, the same as sent: retry timer \
                         cancelled",
                        body.len() + 4
                    ));
                    stop_at = Some(clock.now() + linger);
                } else {
                    step("another reply: the same announcement again".into());
                }
            }
        }
        if stop_at.is_some_and(|at| clock.now() >= at) {
            let s = |n: u32, one: &str, many: &str| {
                format!("{n} {}", if n == 1 { one } else { many })
            };
            step(format!(
                "{} sent, {} back, {} fired",
                s(sent, "copy", "copies"),
                s(replies, "reply", "replies"),
                s(sent - 1, "retry timer", "retry timers")
            ));
            return Ok(sent);
        }
    }
}

// --- chapter 7's phones: a crowd that talks, two messages in a row, and
// a phone that hangs up before its reply ---

/// Chetan's crowd: `phones` phones, each sending `line` (framed) again as
/// soon as its reply is back, for `secs` seconds. Returns every reply's
/// time, from sent to back.
pub fn crowd(
    to: SocketAddr,
    phones: usize,
    secs: f64,
    line: &[u8],
) -> io::Result<Vec<Duration>> {
    let framed = Arc::new(frame(line));
    // Chapter 8: every phone connects first; then they all start together.
    let mut lines = Vec::with_capacity(phones);
    for _ in 0..phones {
        let phone = TcpStream::connect(to)?;
        phone.set_read_timeout(Some(Duration::from_secs(30)))?;
        lines.push(phone);
    }
    let start = Instant::now() + Duration::from_millis(200);
    let stop = start + Duration::from_secs_f64(secs);
    let mut talkers = Vec::new();
    for mut phone in lines {
        let framed = Arc::clone(&framed);
        talkers.push(thread::spawn(move || -> io::Result<Vec<Duration>> {
            let mut took = Vec::new();
            let mut back = vec![0u8; framed.len()];
            if let Some(rest) = start.checked_duration_since(Instant::now()) {
                thread::sleep(rest);
            }
            while Instant::now() < stop {
                let t = Instant::now();
                phone.write_all(&framed)?;
                phone.read_exact(&mut back)?;
                took.push(t.elapsed());
                if back[..] != framed[..] {
                    return Err(io::Error::other("a reply differs"));
                }
            }
            Ok(took)
        }));
    }
    let mut all = Vec::new();
    for t in talkers {
        all.extend(t.join().expect("a phone's thread")?);
    }
    Ok(all)
}

/// Two messages in one write: Gudiya's photo, then her announcement. The
/// replies must come back in that order, whichever job finishes first.
pub fn photo_then_line(to: SocketAddr) -> io::Result<()> {
    let start = Instant::now();
    let mut phone = TcpStream::connect(to)?;
    let me = phone.local_addr()?;
    let ms = || start.elapsed().as_secs_f64() * 1000.0;
    let (a, b) = (frame(&photo()), frame(GUDIYA.as_bytes()));
    let mut wire = a.clone();
    wire.extend_from_slice(&b);
    phone.set_read_timeout(Some(Duration::from_secs(30)))?;
    phone.write_all(&wire)?;
    println!(
        "phone {me}: sent the photo ({} bytes) and then the announcement \
         ({} bytes) at {:.1} ms",
        a.len(),
        b.len(),
        ms()
    );
    let mut back = vec![0u8; a.len()];
    phone.read_exact(&mut back)?;
    if back != a {
        return Err(io::Error::other("the first reply is not the photo"));
    }
    println!("phone {me}: first reply: the photo, at {:.1} ms", ms());
    let mut back = vec![0u8; b.len()];
    phone.read_exact(&mut back)?;
    if back != b {
        return Err(io::Error::other("the second reply is not the line"));
    }
    println!(
        "phone {me}: second reply: the announcement, at {:.1} ms: in the \
         order sent",
        ms()
    );
    Ok(())
}

/// A phone sends Gudiya's photo and hangs up at once; 1 ms later a second
/// phone sends the announcement. The second phone must get its own reply,
/// and nothing else.
pub fn photo_and_hang_up(to: SocketAddr) -> io::Result<()> {
    let start = Instant::now();
    let ms = || start.elapsed().as_secs_f64() * 1000.0;
    let mut first = TcpStream::connect(to)?;
    let me = first.local_addr()?;
    first.write_all(&frame(&photo()))?;
    drop(first);
    println!("phone {me}: sent the photo and hung up at {:.1} ms", ms());
    thread::sleep(Duration::from_millis(1));
    let line = frame(GUDIYA.as_bytes());
    let mut second = TcpStream::connect(to)?;
    let me = second.local_addr()?;
    second.set_read_timeout(Some(Duration::from_secs(5)))?;
    second.write_all(&line)?;
    let mut back = vec![0u8; line.len()];
    second.read_exact(&mut back)?;
    let came = ms();
    if back != line {
        return Err(io::Error::other("the second phone got another's reply"));
    }
    // Nothing more may come: wait a little, then look.
    second.set_read_timeout(Some(Duration::from_millis(300)))?;
    let mut more = [0u8; 1];
    match second.read(&mut more) {
        Ok(n) if n > 0 => {
            return Err(io::Error::other("the second phone got extra bytes"));
        }
        _ => {}
    }
    println!(
        "phone {me}: sent the announcement; its own {} bytes came back at \
         {came:.1} ms, and nothing else in the next 300 ms",
        line.len(),
    );
    Ok(())
}

/// Writes all of `bytes` on a non-blocking line that has room (a desk's
/// one announcement always fits in the kernel's room).
fn send_all(line: &mut TcpStream, bytes: &[u8]) -> io::Result<()> {
    let n = line.write(bytes)?;
    if n == bytes.len() {
        Ok(())
    } else {
        Err(io::Error::other("the kernel took only part"))
    }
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
    fn a_silent_phone_is_hung_up_on() {
        let a = start(Options {
            idle: Some(200),
            timers: Kind::Heap,
            ..Options::default()
        });
        let line = frame(GUDIYA.as_bytes());
        let t = Instant::now();
        let mut p = call(a, &line, Duration::from_secs(5)).unwrap();
        // Silent from here: the server hangs up after 200 ms.
        let mut b = [0u8; 1];
        assert_eq!(p.read(&mut b).unwrap(), 0);
        let ms = t.elapsed().as_millis();
        assert!((200..2000).contains(&ms), "{ms}");
    }

    #[test]
    fn a_phone_that_talks_keeps_its_line() {
        for timers in [Kind::List, Kind::Heap, Kind::Wheel] {
            let a = start(Options {
                idle: Some(300),
                timers,
                ..Options::default()
            });
            let line = frame(GUDIYA.as_bytes());
            let mut p = call(a, &line, Duration::from_secs(5)).unwrap();
            for _ in 0..8 {
                thread::sleep(Duration::from_millis(100));
                p.write_all(&line).unwrap();
                let mut back = vec![0u8; line.len()];
                p.read_exact(&mut back).unwrap();
            }
        }
    }

    #[test]
    fn the_desk_retries_once_the_server_answers() {
        let a = start(Options::default());
        let sent = call_with_retry(a, GUDIYA.as_bytes(), 500, 4, 50).unwrap();
        assert_eq!(sent, 1); // the reply came before the timer
    }

    #[test]
    fn a_bad_length_is_hung_up_on() {
        let a = start(Options::default());
        // Unframed, "Gudi" reads as a length of about 1.2 billion bytes.
        let r = call(a, GUDIYA.as_bytes(), Duration::from_secs(5));
        assert!(r.is_err());
    }
}
