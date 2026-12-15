//! Chapter 2: one thread for every phone. Each socket is non-blocking, so
//! `accept` and `read` answer at once: a phone, some bytes, or "not now"
//! (EAGAIN, which Rust's standard library reports as `WouldBlock`). The
//! loop asks every socket in turn, again and again.
//!
//! The standard library's `set_nonblocking` sets the socket's O_NONBLOCK
//! flag, so this module makes no call to the kernel of its own.

use crate::echo::say;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

/// How the loop runs: Karan's sleep after a quiet turn (zero: none), and
/// whether to print every call it makes (`--show`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    pub sleep: Duration,
    pub show: bool,
}

/// One phone on the line: its socket and its number in the log.
struct Phone {
    line: TcpStream,
    n: u64,
}

/// The loop's running totals, read once a second by the report thread.
#[derive(Default)]
pub struct Totals {
    pub turns: AtomicU64,
    pub calls: AtomicU64,
    pub not_now: AtomicU64,
    pub phones: AtomicU64,
    pub dropped: AtomicU64,
}

/// One thread asks every phone in turn and never waits on any of them.
pub fn serve_by_asking(listener: TcpListener, opts: Options) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let totals = Arc::new(Totals::default());
    if !opts.show {
        report_every_second(Arc::clone(&totals));
    }
    let mut watch = Watch::new(opts.show);
    let mut phones: Vec<Phone> = Vec::new();
    let mut buf = [0u8; 4096];
    let (mut calls, mut not_now, mut next_n) = (0u64, 0u64, 1u64);
    for turn in 1u64.. {
        let mut heard = false;
        // Is anyone calling? accept answers at once: a phone, or not now.
        loop {
            calls += 1;
            let t = watch.start();
            match listener.accept() {
                Ok((line, from)) => {
                    line.set_nonblocking(true)?;
                    watch.call(t, format!("accept -> phone {next_n}, {from}"));
                    phones.push(Phone { line, n: next_n });
                    next_n += 1;
                    heard = true;
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    not_now += 1;
                    watch.not_now(t, || "accept".into(), &e);
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        // Then ask every phone on the line, in turn: anything for me?
        let mut i = 0;
        while i < phones.len() {
            calls += 1;
            let p = &mut phones[i];
            let t = watch.start();
            match p.line.read(&mut buf) {
                Ok(0) => {
                    watch.call(t, format!("read phone {} -> 0: hung up", p.n));
                    phones.swap_remove(i);
                    heard = true;
                    continue;
                }
                Ok(n) => {
                    watch.call(t, format!("read phone {} -> {n} bytes", p.n));
                    heard = true;
                    calls += 1;
                    let t = watch.start();
                    // A short line fits in the kernel's room for bytes
                    // going out. If a reply ever does not fit at once, this
                    // server hangs up on that phone and counts it.
                    if p.line.write_all(&buf[..n]).is_err() {
                        totals.dropped.fetch_add(1, Relaxed);
                        phones.swap_remove(i);
                        continue;
                    }
                    watch.call(t, format!("write phone {} -> {n} bytes", p.n));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    not_now += 1;
                    watch.not_now(t, || format!("read phone {}", p.n), &e);
                }
                Err(_) => {
                    phones.swap_remove(i);
                    continue;
                }
            }
            i += 1;
        }
        watch.end_turn(turn, heard);
        totals.turns.store(turn, Relaxed);
        totals.calls.store(calls, Relaxed);
        totals.not_now.store(not_now, Relaxed);
        totals.phones.store(phones.len() as u64, Relaxed);
        // Karan's fix: when nobody said anything, sleep before asking again.
        if !heard && !opts.sleep.is_zero() {
            thread::sleep(opts.sleep);
        }
    }
    Ok(())
}

/// Once a second: phones on the line, what the loop did in that second,
/// and the server's own memory and CPU time, as `ps` reports them.
fn report_every_second(totals: Arc<Totals>) {
    thread::spawn(move || {
        let mut last = (0, 0, 0, own_cpu_secs().unwrap_or(0.0));
        let mut at = Instant::now();
        loop {
            thread::sleep(Duration::from_secs(1));
            let now = (
                totals.turns.load(Relaxed),
                totals.calls.load(Relaxed),
                totals.not_now.load(Relaxed),
                own_cpu_secs().unwrap_or(0.0),
            );
            let secs = at.elapsed().as_secs_f64();
            at = Instant::now();
            let rss = crate::echo::own_memory_kib().map_or(0, |m| m.0);
            let per = |a: u64, b: u64| ((a - b) as f64 / secs).round();
            say(&format!(
                "phones on the line: {}, threads: 2; resident {rss} KiB; \
                 a second: {} turns, {} calls, {} \"not now\"; \
                 CPU {:.1}% of one core",
                totals.phones.load(Relaxed),
                per(now.0, last.0),
                per(now.1, last.1),
                per(now.2, last.2),
                (now.3 - last.3) / secs * 100.0
            ));
            let dropped = totals.dropped.load(Relaxed);
            if dropped > 0 {
                say(&format!("replies that did not fit: {dropped}"));
            }
            last = now;
        }
    });
}

/// The CPU time this process has used so far, in seconds: user and
/// system time together. Linux keeps it in /proc/self/stat (in ticks of
/// 1/100 s); elsewhere `ps -o time=` prints it as minutes:seconds.
pub fn own_cpu_secs() -> Option<f64> {
    if let Ok(stat) = std::fs::read_to_string("/proc/self/stat") {
        let after = &stat[stat.rfind(')')? + 1..];
        let f: Vec<&str> = after.split_whitespace().collect();
        let ticks =
            f.get(11)?.parse::<f64>().ok()? + f.get(12)?.parse::<f64>().ok()?;
        return Some(ticks / 100.0);
    }
    let pid = std::process::id().to_string();
    let out = Command::new("ps")
        .args(["-o", "time=", "-p", &pid])
        .output()
        .ok()?;
    parse_cpu_time(String::from_utf8_lossy(&out.stdout).trim())
}

/// "1:02.50" (minutes:seconds) or "1:01:02.50" (hours too) in seconds.
pub fn parse_cpu_time(s: &str) -> Option<f64> {
    let mut secs = 0.0;
    for part in s.split(':') {
        secs = secs * 60.0 + part.parse::<f64>().ok()?;
    }
    Some(secs)
}

/// `--show`: every call the loop makes, with what it returned and how
/// long it took. Quiet turns (every call said "not now") are counted and
/// printed as one line, so a log of a few seconds stays short.
struct Watch {
    on: bool,
    turn: Vec<String>,
    quiet: Option<(u64, u64, u64)>, // first quiet turn, turns, calls
}

impl Watch {
    fn new(on: bool) -> Self {
        Watch {
            on,
            turn: Vec::new(),
            quiet: None,
        }
    }

    fn start(&self) -> Option<Instant> {
        self.on.then(Instant::now)
    }

    fn call(&mut self, t: Option<Instant>, what: String) {
        if let Some(t) = t {
            let us = t.elapsed().as_secs_f64() * 1e6;
            self.turn.push(format!("{what} ({us:.1} µs)"));
        }
    }

    fn not_now<F>(&mut self, t: Option<Instant>, call: F, e: &io::Error)
    where
        F: FnOnce() -> String,
    {
        if t.is_some() {
            self.call(t, format!("{} -> not now: {e}", call()));
        }
    }

    fn end_turn(&mut self, turn: u64, heard: bool) {
        if !self.on {
            return;
        }
        if heard {
            if let Some((first, turns, calls)) = self.quiet.take() {
                say(&format!(
                    "turns {first} to {}: {calls} calls, every one \"not now\"",
                    first + turns - 1
                ));
            }
            for line in self.turn.drain(..) {
                say(&format!("turn {turn}: {line}"));
            }
        } else {
            let calls = self.turn.len() as u64;
            self.turn.clear();
            let q = self.quiet.get_or_insert((turn, 0, 0));
            q.1 += 1;
            q.2 += calls;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, call, load};
    use std::net::SocketAddr;

    fn start(opts: Options) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        thread::spawn(move || serve_by_asking(l, opts));
        a
    }

    #[test]
    fn a_read_with_nothing_there_says_not_now() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let _phone = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (mut line, _) = l.accept().unwrap();
        line.set_nonblocking(true).unwrap();
        let e = line.read(&mut [0u8; 16]).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::WouldBlock);
    }

    #[test]
    fn the_second_phone_does_not_wait_for_the_first() {
        let a = start(Options::default());
        let first = call(a, b"one\n", Duration::from_secs(5)).unwrap();
        // The first phone is still on the line; the second gets its reply.
        let _second = call(a, b"two\n", Duration::from_secs(5)).unwrap();
        drop(first);
    }

    #[test]
    fn one_thread_answers_many_phones() {
        let a = start(Options::default());
        let (count, held) = load(a, 50, GUDIYA.as_bytes());
        assert_eq!(
            (count.connected, count.replied, count.refused),
            (50, 50, 0)
        );
        assert_eq!(held.len(), 50);
    }

    #[test]
    fn with_a_sleep_it_still_answers() {
        let a = start(Options {
            sleep: Duration::from_millis(10),
            show: false,
        });
        let (count, _held) = load(a, 5, GUDIYA.as_bytes());
        assert_eq!(count.replied, 5);
    }

    #[test]
    fn a_phone_on_the_list_is_16_bytes() {
        // The socket's number (4 bytes) and the phone's number (8 bytes),
        // with 4 bytes of padding so the 8-byte number lines up.
        assert_eq!(std::mem::size_of::<Phone>(), 16);
    }

    #[test]
    fn cpu_time_reads_minutes_and_hours() {
        assert_eq!(parse_cpu_time("0:03.69"), Some(3.69));
        assert_eq!(parse_cpu_time("1:02.50"), Some(62.5));
        assert_eq!(parse_cpu_time("1:01:02.00"), Some(3662.0));
        assert_eq!(parse_cpu_time("x"), None);
    }
}
