//! Chapter 7: waking the loop from another thread. The loop sleeps in
//! kevent or epoll_wait until a line is lit; a worker in the back room that
//! has finished a job has no line of its own, so it is given one. Three
//! ways to make one, each a lamp the loop already knows how to watch:
//!
//! - a pipe, on both kernels: the worker writes 1 byte into one end, the
//!   loop's end is lit, and the loop reads the byte back out;
//! - an eventfd, on Linux: one descriptor, a counter the worker adds 1 to
//!   (8 bytes written), read back to 0 by the loop;
//! - kqueue's user event, EVFILT_USER, on the Mac: no descriptor and no
//!   bytes, one kevent call with NOTE_TRIGGER from the worker.

use crate::poller::Poller;
use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::thread;
use std::time::{Duration, Instant};

#[cfg(target_os = "macos")]
use crate::sys::kqueue::UserTrigger;
#[cfg(target_os = "linux")]
use crate::sys::wake::eventfd;
use crate::sys::wake::pipe;

/// Which way (`--wake pipe|eventfd|user`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum How {
    Pipe,
    EventFd,
    User,
}

impl How {
    pub fn parse(s: &str) -> Option<How> {
        match s {
            "pipe" => Some(How::Pipe),
            "eventfd" => Some(How::EventFd),
            "user" => Some(How::User),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            How::Pipe => "a pipe",
            How::EventFd => "an eventfd",
            How::User => "kqueue's user event (EVFILT_USER)",
        }
    }

    /// The way mela uses unless told otherwise: the kernel's own.
    pub fn best() -> How {
        if cfg!(target_os = "linux") {
            How::EventFd
        } else {
            How::User
        }
    }
}

/// The back room's line to the loop. Any thread may `wake`; the loop
/// `clear`s it when the wake-up is handed back.
pub struct WakeUp {
    how: How,
    /// The loop's end (pipe), or the eventfd itself.
    read: Option<File>,
    /// The worker's end (pipe), or the eventfd again.
    write: Option<File>,
    #[cfg(target_os = "macos")]
    user: Option<UserTrigger>,
}

impl WakeUp {
    /// Makes the line and puts it on the poller's list.
    pub fn new(poller: &mut Poller, how: How) -> io::Result<WakeUp> {
        let mut w = WakeUp {
            how,
            read: None,
            write: None,
            #[cfg(target_os = "macos")]
            user: None,
        };
        match how {
            How::Pipe => {
                let (r, wr) = pipe()?;
                poller.watch_wake(r.as_raw_fd())?;
                (w.read, w.write) = (Some(File::from(r)), Some(File::from(wr)));
            }
            #[cfg(target_os = "linux")]
            How::EventFd => {
                let e = File::from(eventfd()?);
                poller.watch_wake(e.as_raw_fd())?;
                w.write = Some(e.try_clone()?);
                w.read = Some(e);
            }
            #[cfg(target_os = "macos")]
            How::User => w.user = Some(poller.watch_user()?),
            _ => {
                return Err(io::Error::new(
                    ErrorKind::Unsupported,
                    format!("{} is not on this machine", how.name()),
                ));
            }
        }
        Ok(w)
    }

    pub fn how(&self) -> How {
        self.how
    }

    /// The descriptor the loop watches (none for the user event).
    pub fn fd(&self) -> Option<RawFd> {
        self.read.as_ref().map(|f| f.as_raw_fd())
    }

    /// From any thread: makes the loop's wait return. A pipe that is full,
    /// or a counter at its top, says "not now": a wake-up is waiting
    /// already, which is all a wake is for.
    pub fn wake(&self) -> io::Result<()> {
        let r = match self.how {
            How::Pipe => self.write_end().write(&[1]).map(|_| ()),
            How::EventFd => {
                self.write_end().write(&1u64.to_ne_bytes()).map(|_| ())
            }
            #[cfg(target_os = "macos")]
            How::User => self.user.as_ref().expect("made").trigger(),
            #[cfg(not(target_os = "macos"))]
            How::User => unreachable!("made only on the Mac"),
        };
        match r {
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(()),
            r => r,
        }
    }

    /// The loop, after its wait handed the wake-up back: empties the pipe
    /// or the counter, so the lamp goes dark. The user event (EV_CLEAR)
    /// goes dark by itself. Returns how many wakes it found: bytes in the
    /// pipe, the counter's value, or 1.
    pub fn clear(&self) -> io::Result<u64> {
        let Some(mut f) = self.read.as_ref() else {
            return Ok(1);
        };
        let mut buf = [0u8; 64];
        let mut wakes = 0;
        loop {
            match f.read(&mut buf) {
                Ok(0) => break,
                Ok(n) if self.how == How::EventFd => {
                    let v: [u8; 8] = buf[..8].try_into().expect("8 bytes");
                    wakes += u64::from_ne_bytes(v);
                    debug_assert_eq!(n, 8);
                }
                Ok(n) => wakes += n as u64,
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(wakes)
    }

    fn write_end(&self) -> &File {
        self.write.as_ref().expect("a pipe or an eventfd has one")
    }
}

/// What `measure` saw: for each wake-up, the time from the worker's wake
/// to the loop's wait returning, and the time the wake call itself took
/// in the worker; and the wakes the loop found when it cleared the line.
pub struct WakeTimes {
    pub back: Vec<Duration>,
    pub call: Vec<Duration>,
    pub found: u64,
}

/// Chetan's measurement of one way: `times` wake-ups, one at a time. The
/// loop goes to sleep in its wait; a second thread gives it 200 µs to get
/// there, notes the time, and wakes it; the loop notes when its wait
/// returned, clears the line, and sleeps again.
pub fn measure(how: How, times: usize) -> io::Result<WakeTimes> {
    let mut poller = Poller::new(4)?;
    let w = Arc::new(WakeUp::new(&mut poller, how)?);
    let start = Instant::now();
    let asleep = Arc::new(AtomicU64::new(0)); // the round the loop waits in
    let sent = Arc::new(AtomicU64::new(0)); // when it was woken, in ns
    let (w2, a2, s2) = (Arc::clone(&w), Arc::clone(&asleep), Arc::clone(&sent));
    let worker = thread::spawn(move || -> io::Result<Vec<Duration>> {
        let mut calls = Vec::with_capacity(times);
        for round in 1..=times as u64 {
            while a2.load(SeqCst) != round {
                thread::yield_now();
            }
            thread::sleep(Duration::from_micros(200));
            s2.store(start.elapsed().as_nanos() as u64, SeqCst);
            let t = Instant::now();
            w2.wake()?;
            calls.push(t.elapsed());
        }
        Ok(calls)
    });
    let mut back = Vec::with_capacity(times);
    let mut found = 0;
    for round in 1..=times as u64 {
        asleep.store(round, SeqCst);
        let lit = poller.wait(5000)?;
        let at = start.elapsed().as_nanos() as u64;
        if lit != 1 || !poller.lit(0).wake {
            return Err(io::Error::other("the wait ended without the wake-up"));
        }
        back.push(Duration::from_nanos(at.saturating_sub(sent.load(SeqCst))));
        found += w.clear()?;
    }
    let call = worker.join().expect("the waking thread")?;
    Ok(WakeTimes { back, call, found })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::thread;

    fn ways() -> Vec<How> {
        if cfg!(target_os = "linux") {
            vec![How::Pipe, How::EventFd]
        } else {
            vec![How::Pipe, How::User]
        }
    }

    #[test]
    fn another_thread_wakes_the_loop() {
        for how in ways() {
            let mut poller = Poller::new(4).unwrap();
            let w = Arc::new(WakeUp::new(&mut poller, how).unwrap());
            assert_eq!(poller.wait(0).unwrap(), 0, "{how:?}: dark at first");
            let w2 = Arc::clone(&w);
            thread::spawn(move || w2.wake().unwrap()).join().unwrap();
            assert_eq!(poller.wait(1000).unwrap(), 1, "{how:?}");
            assert!(poller.lit(0).wake, "{how:?}");
            assert_eq!(w.clear().unwrap(), 1, "{how:?}");
            assert_eq!(poller.wait(0).unwrap(), 0, "{how:?}: dark again");
        }
    }

    #[test]
    fn a_hundred_wake_ups_each_way() {
        for how in ways() {
            let m = measure(how, 100).unwrap();
            assert_eq!((m.back.len(), m.call.len(), m.found), (100, 100, 100));
        }
    }

    #[test]
    fn three_wakes_before_the_loop_looks_are_one_lamp() {
        for how in ways() {
            let mut poller = Poller::new(4).unwrap();
            let w = WakeUp::new(&mut poller, how).unwrap();
            for _ in 0..3 {
                w.wake().unwrap();
            }
            assert_eq!(poller.wait(1000).unwrap(), 1, "{how:?}");
            let found = w.clear().unwrap();
            // A pipe holds 3 bytes and an eventfd counts 3; the user event
            // keeps no count.
            let expect = if how == How::User { 1 } else { 3 };
            assert_eq!(found, expect, "{how:?}");
            assert_eq!(poller.wait(0).unwrap(), 0, "{how:?}");
        }
    }
}
