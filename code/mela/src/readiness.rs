//! Chapter 3: the kernel says which lines are lit. One thread hands the
//! kernel the list of every line and waits, using no CPU, until at least
//! one has something to read: first with select (Karan's), then with poll.
//! Either way the kernel looks at every line on every call, and so does
//! our loop, to find the lit ones.

use crate::echo::say;
use crate::sys::cpu::own_cpu;
use crate::sys::poll::{self, pollfd};
use crate::sys::select::{self, FD_SETSIZE, FdSet};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::thread;
use std::time::{Duration, Instant};

/// How the loop runs.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// poll's timeout in ms: -1 waits as long as it takes, 0 never waits.
    pub wait_ms: i32,
    /// Print every call the loop makes (`--show`).
    pub show: bool,
    /// The bits in select's set: FD_SETSIZE, or Karan's bigger set.
    pub set_bits: usize,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            wait_ms: -1,
            show: false,
            set_bits: FD_SETSIZE,
        }
    }
}

/// One phone on the line: its socket and its number in the log.
pub(crate) struct Phone {
    pub(crate) line: TcpStream,
    pub(crate) n: u64,
}

/// The loop's running totals, read once a second by the report thread.
#[derive(Default)]
pub(crate) struct Totals {
    pub(crate) wakeups: AtomicU64,
    pub(crate) looked: AtomicU64,
    pub(crate) phones: AtomicU64,
    pub(crate) misfits: AtomicU64,
    pub(crate) dropped: AtomicU64,
}

/// What one read on a lit line found.
pub(crate) enum Heard {
    Nothing,
    Echoed(usize),
    HungUp,
    /// The read or the write failed (a reset, a reply that did not fit):
    /// the loop hangs up on that phone.
    Broken(io::Error),
}

/// Reads what a lit phone sent and sends it back.
pub(crate) fn serve(p: &mut Phone, buf: &mut [u8], t: &Totals) -> Heard {
    match p.line.read(buf) {
        Ok(0) => Heard::HungUp,
        Ok(n) => {
            // A short line fits in the kernel's room for bytes going out;
            // if a reply ever does not, hang up on that phone and count it.
            if let Err(e) = p.line.write_all(&buf[..n]) {
                t.dropped.fetch_add(1, Relaxed);
                return Heard::Broken(e);
            }
            Heard::Echoed(n)
        }
        // A lamp can light for a moment and go out: nothing to read.
        Err(e) if e.kind() == ErrorKind::WouldBlock => Heard::Nothing,
        Err(e) => Heard::Broken(e),
    }
}

/// What `--show` prints for one read: "read phone 2 -> 88 bytes" and so on.
pub(crate) fn said(p: &Phone, heard: &Heard) -> String {
    match heard {
        Heard::Echoed(n) => {
            format!("read and write phone {} -> {n} bytes", p.n)
        }
        Heard::HungUp => format!("read phone {} -> 0: hung up", p.n),
        Heard::Nothing => format!("read phone {} -> not now", p.n),
        Heard::Broken(e) => format!("phone {} -> {e}: hung up", p.n),
    }
}

/// Karan's server: select, with a set of `opts.set_bits` bits.
pub fn serve_by_select(listener: TcpListener, opts: Options) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let totals = Arc::new(Totals::default());
    report_every_second(Arc::clone(&totals));
    let me = listener.as_raw_fd();
    let mut set = FdSet::new(opts.set_bits);
    let mut phones: Vec<Phone> = Vec::new();
    let (mut buf, mut next_n, mut wakeups) = ([0u8; 4096], 1u64, 0u64);
    loop {
        // Every turn: one bit for the listening socket and every phone.
        set.clear();
        set.insert(me);
        let mut high = me;
        for p in &phones {
            set.insert(p.line.as_raw_fd());
            high = high.max(p.line.as_raw_fd());
        }
        let nfds = high as usize + 1;
        select::select(nfds, &mut set).map_err(|e| {
            io::Error::new(e.kind(), format!("select({nfds}): {e}"))
        })?;
        wakeups += 1;
        totals.wakeups.store(wakeups, Relaxed);
        totals.looked.fetch_add(nfds as u64, Relaxed);
        if set.contains(me) {
            while let Some((line, from)) = accept(&listener)? {
                let fd = line.as_raw_fd();
                if fd as usize >= set.bits() {
                    // The set has no bit for this phone: it could never be
                    // told when this phone speaks.
                    if totals.misfits.fetch_add(1, Relaxed) == 0 {
                        say(&format!(
                            "phone {next_n} from {from} is file descriptor \
                             {fd}; the set has bits for 0 to {} \
                             (FD_SETSIZE {FD_SETSIZE}): hanging up",
                            set.bits() - 1
                        ));
                    }
                } else {
                    phones.push(Phone { line, n: next_n });
                }
                next_n += 1;
            }
        }
        let mut i = 0;
        while i < phones.len() {
            let fd = phones[i].line.as_raw_fd();
            if set.contains(fd)
                && matches!(
                    serve(&mut phones[i], &mut buf, &totals),
                    Heard::HungUp | Heard::Broken(_)
                )
            {
                phones.swap_remove(i);
                continue;
            }
            i += 1;
        }
        totals.phones.store(phones.len() as u64, Relaxed);
    }
}

/// accept on the non-blocking listening socket: a phone, or None for
/// "nobody new".
pub(crate) fn accept(
    l: &TcpListener,
) -> io::Result<Option<(TcpStream, std::net::SocketAddr)>> {
    match l.accept() {
        Ok((line, from)) => {
            line.set_nonblocking(true)?;
            Ok(Some((line, from)))
        }
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(None),
        Err(e) => Err(e),
    }
}

/// Aditi's server: poll. `lines[0]` is the listening socket, and
/// `lines[i]` is `phones[i - 1]`'s socket, so the two lists stay in step.
pub fn serve_by_poll(listener: TcpListener, opts: Options) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let totals = Arc::new(Totals::default());
    if !opts.show {
        report_every_second(Arc::clone(&totals));
    }
    let mut lines: Vec<pollfd> = vec![poll::line(listener.as_raw_fd())];
    let mut phones: Vec<Phone> = Vec::new();
    let (mut buf, mut next_n, mut wakeups) = ([0u8; 4096], 1u64, 0u64);
    loop {
        // Wait, using no CPU, until the kernel finds a lit line.
        let t = Instant::now();
        let lit = match poll::poll(&mut lines, opts.wait_ms) {
            Ok(lit) => lit,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        wakeups += 1;
        if opts.show {
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            say(&format!(
                "wake-up {wakeups}: poll over {} line{} waited {ms:.3} ms, \
                 {lit} lit",
                lines.len(),
                if lines.len() == 1 { "" } else { "s" }
            ));
        }
        // The kernel marked the lit lines; to find them, look at every one.
        if lines[0].revents != 0 {
            while let Some((line, from)) = accept(&listener)? {
                if opts.show {
                    say(&format!(
                        "  accept -> phone {next_n}, {from}, file descriptor {}",
                        line.as_raw_fd()
                    ));
                }
                lines.push(poll::line(line.as_raw_fd()));
                phones.push(Phone { line, n: next_n });
                next_n += 1;
            }
        }
        let mut i = 1;
        while i < lines.len() {
            if lines[i].revents == 0 {
                i += 1;
                continue;
            }
            let p = &mut phones[i - 1];
            let heard = serve(p, &mut buf, &totals);
            if opts.show {
                say(&format!("  {}", said(p, &heard)));
            }
            if let Heard::HungUp | Heard::Broken(_) = heard {
                lines.swap_remove(i);
                phones.swap_remove(i - 1);
                continue; // the line moved into place i is looked at next
            }
            i += 1;
        }
        totals.wakeups.store(wakeups, Relaxed);
        totals.looked.fetch_add(lines.len() as u64, Relaxed);
        totals.phones.store(phones.len() as u64, Relaxed);
    }
}

/// Once a second: phones on the line, wake-ups, lines looked at, and the
/// server's CPU time as a share of one core, split into the kernel's part
/// and mela's own (getrusage: no `ps`, so no file descriptor is opened).
pub(crate) fn report_every_second(totals: Arc<Totals>) {
    thread::spawn(move || {
        let zero = (Duration::ZERO, Duration::ZERO);
        let mut last = (0, 0, own_cpu().unwrap_or(zero));
        let mut at = Instant::now();
        let mut said = (0, 0);
        loop {
            thread::sleep(Duration::from_secs(1));
            let now = (
                totals.wakeups.load(Relaxed),
                totals.looked.load(Relaxed),
                own_cpu().unwrap_or(zero),
            );
            let secs = at.elapsed().as_secs_f64();
            at = Instant::now();
            let per = |a: u64, b: u64| ((a - b) as f64 / secs).round();
            let pct = |a: Duration, b: Duration| {
                (a.as_secs_f64() - b.as_secs_f64()) / secs * 100.0
            };
            let (user, system) =
                (pct(now.2.0, last.2.0), pct(now.2.1, last.2.1));
            let wakeups = per(now.0, last.0);
            let each = if wakeups > 0.0 {
                format!(", {:.1} µs a wake-up", (user + system) * 1e4 / wakeups)
            } else {
                String::new()
            };
            say(&format!(
                "phones on the line: {}, threads: 2; a second: {wakeups} \
                 wake-ups, {} lines looked at; CPU {:.2}% of one core \
                 (kernel {:.2}%, mela {:.2}%){each}",
                totals.phones.load(Relaxed),
                per(now.1, last.1),
                user + system,
                system,
                user
            ));
            let gone =
                (totals.misfits.load(Relaxed), totals.dropped.load(Relaxed));
            if gone.0 != said.0 {
                say(&format!("phones that did not fit: {}", gone.0));
            }
            if gone.1 != said.1 {
                say(&format!("replies that did not fit: {}", gone.1));
            }
            said = gone;
            last = now;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, call, load};
    use std::net::SocketAddr;

    fn start(f: fn(TcpListener, Options) -> io::Result<()>) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        thread::spawn(move || f(l, Options::default()));
        a
    }

    #[test]
    fn poll_answers_many_phones() {
        let a = start(serve_by_poll);
        let (count, held) = load(a, 50, GUDIYA.as_bytes());
        assert_eq!((count.connected, count.replied), (50, 50));
        // The 50 are still on the line; one more gets its reply.
        let _p = call(a, b"the desk\n", Duration::from_secs(5)).unwrap();
        drop(held);
    }

    #[test]
    fn select_answers_many_phones() {
        let a = start(serve_by_select);
        let (count, _held) = load(a, 50, GUDIYA.as_bytes());
        assert_eq!((count.connected, count.replied), (50, 50));
    }

    #[test]
    fn a_hung_up_phone_leaves_both_lists() {
        let a = start(serve_by_poll);
        for _ in 0..3 {
            drop(call(a, b"hello\n", Duration::from_secs(5)).unwrap());
        }
        let _p = call(a, b"still here\n", Duration::from_secs(5)).unwrap();
    }

    #[test]
    fn a_phone_on_the_list_is_16_bytes_and_its_line_8() {
        assert_eq!(std::mem::size_of::<Phone>(), 16);
        assert_eq!(std::mem::size_of::<pollfd>(), 8);
    }
}
