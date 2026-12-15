//! Chapter 4: the event loop. One thread puts every line on the kernel's
//! list once, then sleeps until the kernel hands back the lit lines, serves
//! only those, and sleeps again. kqueue on the Mac, epoll on Linux, through
//! `poller`. The dark lines are never looked at, by the kernel or by us.

use crate::echo::say;
use crate::poller::{KERNEL, Poller, Trigger};
use crate::readiness::{
    Heard, Phone, Totals, accept, report_every_second, said, serve,
};
use std::io::{self, ErrorKind};
use std::net::TcpListener;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Instant;

/// How the loop runs.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The lamp (level-triggered) or the drop (edge-triggered).
    pub trigger: Trigger,
    /// Read until "not now" on every lit line (`--drain`), instead of
    /// once per wake-up.
    pub drain: bool,
    /// The wait's timeout in ms: -1 waits as long as it takes, 0 never.
    pub wait_ms: i32,
    /// Print every wake-up and what the loop did with it (`--show`).
    pub show: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            trigger: Trigger::Level,
            drain: false,
            wait_ms: -1,
            show: false,
        }
    }
}

/// The event loop: wait for lit lines, serve them, wait again.
pub fn serve_lit_lines(
    listeners: Vec<TcpListener>,
    opts: Options,
) -> io::Result<()> {
    let mut poller = Poller::new(1024)?;
    for l in &listeners {
        l.set_nonblocking(true)?;
        poller.watch(l.as_raw_fd(), opts.trigger)?;
    }
    let totals = Arc::new(Totals::default());
    if !opts.show {
        report_every_second(Arc::clone(&totals));
    }
    // phones[fd]: the phone whose socket is file descriptor fd, if any.
    let mut phones: Vec<Option<Phone>> = Vec::new();
    let (mut buf, mut next_n, mut on_line) = ([0u8; 4096], 1u64, 0u64);
    let (mut wakeups, mut looked) = (0u64, 0u64);
    loop {
        // Sleep, using no CPU, until the kernel hands back lit lines.
        let t = Instant::now();
        let lit = match poller.wait(opts.wait_ms) {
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
        // Only the lit lines. Nobody looks at the dark ones.
        for i in 0..lit {
            let lamp = poller.lit(i);
            if let Some(l) = listeners.iter().find(|l| l.as_raw_fd() == lamp.fd)
            {
                if opts.show {
                    say(&format!(
                        "  lit: the listening socket, file descriptor {}{}",
                        lamp.fd,
                        waiting(lamp.waiting, "call")
                    ));
                }
                while let Some((line, from)) = accept(l)? {
                    let fd = line.as_raw_fd();
                    poller.watch(fd, opts.trigger)?;
                    if opts.show {
                        say(&format!(
                            "  accept -> phone {next_n}, {from}, file \
                             descriptor {fd}"
                        ));
                    }
                    let at = fd as usize;
                    if phones.len() <= at {
                        phones.resize_with(at + 1, || None);
                    }
                    phones[at] = Some(Phone { line, n: next_n });
                    next_n += 1;
                    on_line += 1;
                }
                continue;
            }
            let at = lamp.fd as usize;
            let Some(p) = phones.get_mut(at).and_then(Option::as_mut) else {
                continue;
            };
            if opts.show {
                say(&format!(
                    "  lit: phone {}, file descriptor {}{}",
                    p.n,
                    lamp.fd,
                    waiting(lamp.waiting, "byte")
                ));
            }
            let mut gone = false;
            loop {
                let heard = serve(p, &mut buf, &totals);
                if opts.show {
                    say(&format!("  {}", said(p, &heard)));
                }
                match heard {
                    // Level: one read a wake-up; bytes left keep it lit.
                    // Edge: the kernel will not say again, so read until
                    // "not now" (epoll(7)), unless told to read once.
                    Heard::Echoed(_) if opts.drain => continue,
                    Heard::Echoed(_) | Heard::Nothing => break,
                    Heard::HungUp | Heard::Broken(_) => {
                        gone = true;
                        break;
                    }
                }
            }
            if gone {
                // Closing the socket takes it off the kernel's list too.
                phones[at] = None;
                on_line -= 1;
            }
        }
        totals.wakeups.store(wakeups, Relaxed);
        totals.looked.store(looked, Relaxed);
        totals.phones.store(on_line, Relaxed);
    }
}

/// ", 88 bytes waiting": what kqueue said was waiting (epoll does not say).
fn waiting(n: Option<usize>, what: &str) -> String {
    match n {
        Some(n) => {
            format!(", {n} {what}{} waiting", if n == 1 { "" } else { "s" })
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, PHOTO, call, call_photo, load_across};
    use std::net::SocketAddr;
    use std::thread;
    use std::time::Duration;

    fn start(opts: Options) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        thread::spawn(move || serve_lit_lines(vec![l], opts));
        a
    }

    fn edge(drain: bool) -> Options {
        Options {
            trigger: Trigger::Edge,
            drain,
            ..Options::default()
        }
    }

    #[test]
    fn the_lamp_answers_many_phones() {
        let a = start(Options::default());
        let (count, held) = load_across(&[a], 50, GUDIYA.as_bytes());
        assert_eq!((count.connected, count.replied), (50, 50));
        let _p = call(a, b"the desk\n", Duration::from_secs(5)).unwrap();
        drop(held);
    }

    #[test]
    fn two_ports_one_loop() {
        let ls: Vec<TcpListener> = (0..2)
            .map(|_| TcpListener::bind("127.0.0.1:0").unwrap())
            .collect();
        let at: Vec<SocketAddr> =
            ls.iter().map(|l| l.local_addr().unwrap()).collect();
        thread::spawn(move || serve_lit_lines(ls, Options::default()));
        let (count, _held) = load_across(&at, 40, GUDIYA.as_bytes());
        assert_eq!((count.connected, count.replied), (40, 40));
    }

    #[test]
    fn the_photo_comes_back_from_the_lamp_and_the_drained_drop() {
        for opts in [Options::default(), edge(true)] {
            let a = start(opts);
            let (_p, back) = call_photo(a, Duration::from_secs(5)).unwrap();
            assert_eq!(back, PHOTO);
        }
    }

    #[test]
    fn karans_drop_leaves_the_photo_waiting() {
        let a = start(edge(false));
        let (_p, back) = call_photo(a, Duration::from_millis(500)).unwrap();
        assert!(back < PHOTO, "{back} of {PHOTO} bytes came back");
    }

    #[test]
    fn a_phone_slot_is_16_bytes() {
        assert_eq!(std::mem::size_of::<Option<Phone>>(), 16);
    }
}
