//! Chapter 1: an echo server that takes one phone at a time, then Karan's
//! fix, a thread per phone, and the small client that calls it.
//!
//! Everything here waits. A read returns only when bytes have come (or the
//! phone hung up), and the thread that called it waits with it.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// Gudiya's announcement, the line the desk sends first: 88 bytes.
pub const GUDIYA: &str = "Gudiya, 5 years, red frock, lost near ghat 3. \
                          Her mother waits at the khoya-paaya tent.\n";

/// The size of Gudiya's photo, the small JPEG the desk took: 30 KiB.
pub const PHOTO: usize = 30_720;

/// mela's stand-in for the photo: 30,720 bytes, the same size as the
/// desk's JPEG, counting 0, 1, 2 ... 255 and round again, so that a byte
/// out of place shows.
pub fn photo() -> Vec<u8> {
    (0..PHOTO).map(|i| (i % 256) as u8).collect()
}

/// Sends back every byte a phone sends, until the phone hangs up.
/// Returns how many bytes it sent back.
pub fn echo(mut phone: TcpStream) -> io::Result<u64> {
    let mut buf = [0u8; 4096];
    let mut total = 0;
    loop {
        // Waits here until the phone sends something or hangs up.
        let n = phone.read(&mut buf)?;
        if n == 0 {
            return Ok(total); // a read of 0 bytes: the phone hung up
        }
        phone.write_all(&buf[..n])?;
        total += n as u64;
    }
}

/// One phone at a time: the next phone waits until this one hangs up.
pub fn serve_one_at_a_time(listener: TcpListener) -> io::Result<()> {
    for (n, phone) in listener.incoming().enumerate() {
        let phone = phone?;
        let from = phone.peer_addr()?;
        say(&format!("phone {} on the line, from {from}", n + 1));
        match echo(phone) {
            Ok(bytes) => {
                say(&format!("phone {} hung up, {bytes} bytes", n + 1))
            }
            Err(e) => say(&format!("phone {}: {e}", n + 1)),
        }
    }
    Ok(())
}

/// Karan's fix: a thread for every phone, so no phone waits for another.
pub fn serve_thread_per_phone(listener: TcpListener) -> io::Result<()> {
    let on_line = Arc::new(AtomicUsize::new(0));
    let spawn_ns = Arc::new(AtomicU64::new(0)); // time spent starting them
    report_every_second(Arc::clone(&on_line), Arc::clone(&spawn_ns));
    for phone in listener.incoming() {
        let phone = phone?;
        let count = Arc::clone(&on_line);
        count.fetch_add(1, SeqCst);
        let t = Instant::now();
        let started = thread::Builder::new().spawn(move || {
            let _ = echo(phone); // this thread waits for this phone only
            count.fetch_sub(1, SeqCst);
        });
        spawn_ns.fetch_add(t.elapsed().as_nanos() as u64, SeqCst);
        if let Err(e) = started {
            on_line.fetch_sub(1, SeqCst);
            say(&format!("could not start a thread for a phone: {e}"));
        }
    }
    Ok(())
}

/// Once a second, if anything changed: phones on the line, threads, and
/// the server's own memory as `ps` reports it.
fn report_every_second(on_line: Arc<AtomicUsize>, spawn_ns: Arc<AtomicU64>) {
    thread::spawn(move || {
        let mut last = (usize::MAX, u64::MAX);
        loop {
            let now = (on_line.load(SeqCst), spawn_ns.load(SeqCst));
            if now != last {
                let (rss, vsz) = own_memory_kib().unwrap_or((0, 0));
                say(&format!(
                    "phones on the line: {}, threads: {}; resident {rss} KiB, \
                     virtual {vsz} KiB; starting the threads took {:.2} ms",
                    now.0,
                    now.0 + 2, // one per phone, the main thread, this one
                    now.1 as f64 / 1e6
                ));
                last = now;
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

/// This process's resident and virtual size in KiB, read with `ps`, the
/// same tool a reader uses (macOS and Linux both print KiB).
pub fn own_memory_kib() -> Option<(u64, u64)> {
    let pid = std::process::id().to_string();
    let out = Command::new("ps")
        .args(["-o", "rss=", "-o", "vsz=", "-p", &pid])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut it = text.split_whitespace().map(|w| w.parse::<u64>());
    Some((it.next()?.ok()?, it.next()?.ok()?))
}

/// One phone: connect, send `line`, and wait for the same bytes back,
/// printing each step as it happens, with the time since the start.
/// Returns the line, still open.
pub fn call(
    to: SocketAddr,
    line: &[u8],
    patience: Duration,
) -> io::Result<TcpStream> {
    let start = Instant::now();
    let mut phone = TcpStream::connect(to)?;
    let me = phone.local_addr()?;
    let step = |what: String| {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("phone {me}: {what} at {ms:.1} ms");
    };
    step(format!("connected to {to}"));
    phone.set_read_timeout(Some(patience))?;
    phone.write_all(line)?;
    step(format!("sent {} bytes", line.len()));
    let mut back = vec![0u8; line.len()];
    phone.read_exact(&mut back)?; // waits until every byte is back
    if back != line {
        return Err(io::Error::other("the reply differs from the line"));
    }
    step(format!("the same {} bytes came back", line.len()));
    Ok(phone)
}

/// The desk sends Gudiya's photo, 30,720 bytes in one write, and waits up
/// to `patience` for them to come back, printing each step. Returns the
/// line, still open, and how many bytes came back.
pub fn call_photo(
    to: SocketAddr,
    patience: Duration,
) -> io::Result<(TcpStream, usize)> {
    let start = Instant::now();
    let mut phone = TcpStream::connect(to)?;
    let me = phone.local_addr()?;
    let step = |what: String| {
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        println!("phone {me}: {what} at {ms:.1} ms");
    };
    step(format!("connected to {to}"));
    let out = photo();
    phone.write_all(&out)?;
    step(format!("sent the photo, {} bytes", out.len()));
    let mut back = vec![0u8; out.len()];
    let mut got = 0;
    let deadline = start + patience;
    while got < back.len() {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        phone.set_read_timeout(Some(left))?;
        match phone.read(&mut back[got..]) {
            Ok(0) => break,
            Ok(n) => got += n,
            Err(e) if is_timeout(&e) => break,
            Err(e) => return Err(e),
        }
    }
    if back[..got] != out[..got] {
        return Err(io::Error::other("the reply differs from the photo"));
    }
    if got == out.len() {
        step(format!("the same {got} bytes came back"));
    } else {
        let s = patience.as_secs_f64();
        step(format!(
            "waited {s} s: {got} of {} bytes came back",
            out.len()
        ));
    }
    Ok((phone, got))
}

/// The desk again: `times` more lines on the same phone, each after a
/// pause of 0 to 20 ms (the same pseudo-random pauses on every run), and
/// how long each one took to come back.
pub fn call_again(
    phone: &mut TcpStream,
    line: &[u8],
    times: usize,
) -> io::Result<Vec<Duration>> {
    let mut seed: u64 = 0x2300_2300_2300_2300;
    let mut took = Vec::with_capacity(times);
    let mut back = vec![0u8; line.len()];
    for _ in 0..times {
        seed ^= seed << 13; // xorshift: a fixed sequence of pauses
        seed ^= seed >> 7;
        seed ^= seed << 17;
        thread::sleep(Duration::from_micros(seed % 20_000));
        let t = Instant::now();
        phone.write_all(line)?;
        phone.read_exact(&mut back)?;
        took.push(t.elapsed());
        if back != line {
            return Err(io::Error::other("the reply differs from the line"));
        }
    }
    Ok(took)
}

/// The desk at a fixed rate: `times` more lines on the same phone, line k
/// sent at k × `every` from the start (at once, if the last reply came
/// later than that), and how long each one took to come back.
pub fn call_every(
    phone: &mut TcpStream,
    line: &[u8],
    times: usize,
    every: Duration,
) -> io::Result<Vec<Duration>> {
    let start = Instant::now();
    let mut took = Vec::with_capacity(times);
    let mut back = vec![0u8; line.len()];
    for k in 0..times as u32 {
        if let Some(rest) = (every * k).checked_sub(start.elapsed()) {
            thread::sleep(rest);
        }
        let t = Instant::now();
        phone.write_all(line)?;
        phone.read_exact(&mut back)?;
        took.push(t.elapsed());
        if back != line {
            return Err(io::Error::other("the reply differs from the line"));
        }
    }
    Ok(took)
}

/// What Chetan counts after a run.
#[derive(Debug, Default, PartialEq)]
pub struct Count {
    pub connected: usize,
    pub replied: usize,
    pub refused: usize,
    pub first_error: Option<String>,
}

/// Chetan's tool: `phones` phones call one after another; each sends
/// `line` and waits for it back. Every line is kept open; the caller
/// decides when to hang them all up (by dropping the returned list).
pub fn load(
    to: SocketAddr,
    phones: usize,
    line: &[u8],
) -> (Count, Vec<TcpStream>) {
    load_across(&[to], phones, line)
}

/// Chetan's tool across several ports of one server: phone k calls
/// `to[k % to.len()]`, so the phones are shared out evenly.
pub fn load_across(
    to: &[SocketAddr],
    phones: usize,
    line: &[u8],
) -> (Count, Vec<TcpStream>) {
    let mut count = Count::default();
    let mut held = Vec::with_capacity(phones);
    for k in 0..phones {
        let mut phone = match TcpStream::connect(to[k % to.len()]) {
            Ok(p) => p,
            Err(e) => {
                count.refused += 1;
                count.first_error.get_or_insert(e.to_string());
                continue;
            }
        };
        count.connected += 1;
        let mut back = vec![0u8; line.len()];
        let ok = phone
            .set_read_timeout(Some(Duration::from_secs(10)))
            .and_then(|_| phone.write_all(line))
            .and_then(|_| phone.read_exact(&mut back));
        match ok {
            Ok(()) if back == line => count.replied += 1,
            Ok(()) => {
                count.first_error.get_or_insert("wrong reply".into());
            }
            // A read that waited its full 10 s and got nothing.
            Err(e) if is_timeout(&e) => {
                count.first_error.get_or_insert("no reply in 10 s".into());
            }
            Err(e) => {
                count.first_error.get_or_insert(e.to_string());
            }
        }
        held.push(phone);
    }
    (count, held)
}

/// A read timeout shows up as one of two kinds, depending on the system.
fn is_timeout(e: &io::Error) -> bool {
    matches!(
        e.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// Chapter 8: the server's name in front of every line `say` prints
/// (`mela desk: ...`); "echo" until a server sets another.
static NAME: OnceLock<&'static str> = OnceLock::new();

pub fn set_name(name: &'static str) {
    let _ = NAME.set(name);
}

/// One line on standard output, with the seconds since the first line,
/// flushed at once so that a log read by another program shows it as it
/// happens.
pub fn say(line: &str) {
    static START: OnceLock<Instant> = OnceLock::new();
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f64();
    let name = NAME.get().copied().unwrap_or("echo");
    let mut out = io::stdout().lock();
    let _ = writeln!(out, "mela {name}: {t:.3} s: {line}");
    let _ = out.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listener() -> (TcpListener, SocketAddr) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        (l, a)
    }

    #[test]
    fn gudiya_is_88_bytes() {
        assert_eq!(GUDIYA.len(), 88);
    }

    #[test]
    fn one_phone_gets_its_line_back() {
        let (l, a) = listener();
        thread::spawn(move || serve_one_at_a_time(l));
        let _p = call(a, GUDIYA.as_bytes(), Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn second_phone_waits_for_the_first() {
        let (l, a) = listener();
        thread::spawn(move || serve_one_at_a_time(l));
        let first = call(a, b"one\n", Duration::from_secs(5)).unwrap();
        // The second phone connects, but no reply comes while the first
        // phone holds the line.
        let waited = call(a, b"two\n", Duration::from_millis(200));
        assert!(waited.is_err());
        drop(first);
        let _p = call(a, b"three\n", Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn thread_per_phone_answers_both() {
        let (l, a) = listener();
        thread::spawn(move || serve_thread_per_phone(l));
        let (count, held) = load(a, 20, b"hello\n");
        assert_eq!(count.connected, 20);
        assert_eq!(count.replied, 20);
        assert_eq!(count.refused, 0);
        assert_eq!(held.len(), 20);
    }

    #[test]
    fn chetan_counts_the_phone_that_waits() {
        let (l, a) = listener();
        thread::spawn(move || serve_one_at_a_time(l));
        let (count, _held) = load(a, 2, b"hello\n");
        assert_eq!((count.connected, count.replied), (2, 1));
        assert_eq!(count.first_error.as_deref(), Some("no reply in 10 s"));
    }
}
