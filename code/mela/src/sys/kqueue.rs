//! kqueue(2) on the Mac: the kernel keeps a list of the lines we asked it
//! to watch, and hands back only the lines that are lit. One call, kevent,
//! changes the list and waits.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::ptr;
use std::sync::Arc;

/// One entry the kernel hands back: which line, and what it found.
pub type Event = libc::kevent;

/// A kqueue: a file descriptor that names the kernel's lists for us.
/// Chapter 7: shared (`Arc`), so that another thread can ring the user
/// event for as long as it holds a `UserTrigger`.
pub struct Kqueue {
    kq: Arc<OwnedFd>,
}

impl Kqueue {
    pub fn new() -> io::Result<Kqueue> {
        // SAFETY: kqueue takes no arguments; it returns a new file
        // descriptor, or -1.
        let fd = unsafe { libc::kqueue() };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a new descriptor that nothing else owns.
        Ok(Kqueue {
            kq: Arc::new(unsafe { OwnedFd::from_raw_fd(fd) }),
        })
    }

    /// Puts `fd` on the list: tell me when it has something to read.
    /// `edge`: EV_CLEAR, tell me once, and again only when more arrives.
    pub fn watch(&self, fd: RawFd, edge: bool) -> io::Result<()> {
        let mut change = empty();
        change.ident = fd as usize;
        change.filter = libc::EVFILT_READ;
        change.flags = libc::EV_ADD | if edge { libc::EV_CLEAR } else { 0 };
        // SAFETY: one change, read from a live local, and an empty event
        // list (null, 0), so the kernel writes nothing back to us.
        let r = unsafe {
            libc::kevent(
                self.kq.as_raw_fd(),
                &change,
                1,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Chapter 8: puts `fd` on the list for both, something to read and
    /// room to write, once and for good, each told once per change
    /// (EV_CLEAR): the library's way, and mio's.
    pub fn watch_both(&self, fd: RawFd) -> io::Result<()> {
        let mut changes = [empty(), empty()];
        for (c, filter) in changes
            .iter_mut()
            .zip([libc::EVFILT_READ, libc::EVFILT_WRITE])
        {
            c.ident = fd as usize;
            c.filter = filter;
            c.flags = libc::EV_ADD | libc::EV_CLEAR;
        }
        // SAFETY: two changes, read from a live local array of two, and an
        // empty event list (null, 0), so the kernel writes nothing back.
        let r = unsafe {
            libc::kevent(
                self.kq.as_raw_fd(),
                changes.as_ptr(),
                2,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Chapter 5: what to watch `fd` for from now on: something to read,
    /// room to write, both or neither. Both filters stay on the list; one
    /// that is switched off (EV_DISABLE) is not handed back until it is
    /// switched on again (EV_ENABLE).
    pub fn change(&self, fd: RawFd, read: bool, write: bool) -> io::Result<()> {
        let on = |yes: bool| {
            if yes {
                libc::EV_ENABLE
            } else {
                libc::EV_DISABLE
            }
        };
        let mut changes = [empty(), empty()];
        changes[0].ident = fd as usize;
        changes[0].filter = libc::EVFILT_READ;
        changes[0].flags = libc::EV_ADD | on(read);
        changes[1].ident = fd as usize;
        changes[1].filter = libc::EVFILT_WRITE;
        changes[1].flags = libc::EV_ADD | on(write);
        // SAFETY: two changes, read from a live local array of two, and an
        // empty event list (null, 0), so the kernel writes nothing back.
        let r = unsafe {
            libc::kevent(
                self.kq.as_raw_fd(),
                changes.as_ptr(),
                2,
                ptr::null_mut(),
                0,
                ptr::null(),
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Chapter 7: puts a user event on the list, EVFILT_USER: no file
    /// descriptor, no line, only a number of our choosing (`ident`) that
    /// another thread can make lit with `UserTrigger::trigger`. EV_CLEAR:
    /// handed back once per trigger, then dark again by itself.
    pub fn watch_user(&self, ident: usize) -> io::Result<()> {
        let mut change = empty();
        change.ident = ident;
        change.filter = libc::EVFILT_USER;
        change.flags = libc::EV_ADD | libc::EV_CLEAR;
        self.apply(&change)
    }

    /// Chapter 7: what another thread needs to make the user event lit.
    pub fn user_trigger(&self, ident: usize) -> UserTrigger {
        UserTrigger {
            kq: Arc::clone(&self.kq),
            ident,
        }
    }

    fn apply(&self, change: &Event) -> io::Result<()> {
        apply(&self.kq, change)
    }

    /// Waits until a watched line is lit, or `timeout_ms` passes (-1: as
    /// long as it takes; 0: do not wait). Fills `events` with the lit
    /// lines, at most `events.len()` of them, and returns how many.
    pub fn wait(
        &self,
        events: &mut [Event],
        timeout_ms: i32,
    ) -> io::Result<usize> {
        let ts = libc::timespec {
            tv_sec: (timeout_ms.max(0) / 1000) as libc::time_t,
            tv_nsec: (timeout_ms.max(0) % 1000) as libc::c_long * 1_000_000,
        };
        let timeout = if timeout_ms < 0 { ptr::null() } else { &ts };
        // SAFETY: no changes (null, 0); `events` is a live, writable slice
        // and the kernel writes at most `events.len()` entries into it;
        // `timeout` is null or points at `ts`, which outlives the call.
        let n = unsafe {
            libc::kevent(
                self.kq.as_raw_fd(),
                ptr::null(),
                0,
                events.as_mut_ptr(),
                events.len() as libc::c_int,
                timeout,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(n as usize)
    }
}

/// One change to the lists, with no wait and nothing handed back.
fn apply(kq: &OwnedFd, change: &Event) -> io::Result<()> {
    // SAFETY: one change, read from a live reference, and an empty event
    // list (null, 0), so the kernel writes nothing back to us.
    let r = unsafe {
        libc::kevent(kq.as_raw_fd(), change, 1, ptr::null_mut(), 0, ptr::null())
    };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Chapter 7: rings kqueue's user event from any thread. It holds the
/// kqueue open (an `Arc`), so the descriptor it names stays the kqueue's.
pub struct UserTrigger {
    kq: Arc<OwnedFd>,
    ident: usize,
}

impl UserTrigger {
    /// NOTE_TRIGGER: make the user event lit; the loop's kevent returns.
    /// One system call, and no bytes to read back afterwards.
    pub fn trigger(&self) -> io::Result<()> {
        let mut change = empty();
        change.ident = self.ident;
        change.filter = libc::EVFILT_USER;
        change.fflags = libc::NOTE_TRIGGER;
        apply(&self.kq, &change)
    }
}

/// A blank entry, for the list the kernel fills.
pub fn empty() -> Event {
    libc::kevent {
        ident: 0,
        filter: 0,
        flags: 0,
        fflags: 0,
        data: 0,
        udata: ptr::null_mut(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};

    fn pair() -> (TcpStream, TcpStream) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let phone = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (line, _) = l.accept().unwrap();
        (phone, line)
    }

    #[test]
    fn a_kevent_is_32_bytes() {
        // ident 8, filter 2, flags 2, fflags 4, data 8, udata 8: kqueue(2).
        assert_eq!(std::mem::size_of::<Event>(), 32);
    }

    #[test]
    fn only_the_lit_line_comes_back_with_its_bytes() {
        let kq = Kqueue::new().unwrap();
        let (_quiet, a) = pair();
        let (mut talker, b) = pair();
        kq.watch(a.as_raw_fd(), false).unwrap();
        kq.watch(b.as_raw_fd(), false).unwrap();
        let mut ev = [empty(); 8];
        assert_eq!(kq.wait(&mut ev, 0).unwrap(), 0);
        talker.write_all(b"hello\n").unwrap();
        assert_eq!(kq.wait(&mut ev, 1000).unwrap(), 1);
        // Copies: the Mac's kevent is a packed struct.
        let (fd, data) = (ev[0].ident, ev[0].data);
        assert_eq!(fd, b.as_raw_fd() as usize);
        assert_eq!(data, 6); // kqueue says how many bytes wait
    }

    #[test]
    fn room_to_write_is_handed_back_only_when_asked_for() {
        let kq = Kqueue::new().unwrap();
        let (_phone, line) = pair();
        kq.watch(line.as_raw_fd(), false).unwrap();
        let mut ev = [empty(); 8];
        assert_eq!(kq.wait(&mut ev, 0).unwrap(), 0); // silent: nothing lit
        kq.change(line.as_raw_fd(), true, true).unwrap();
        assert_eq!(kq.wait(&mut ev, 0).unwrap(), 1); // room to write, at once
        let (filter, room) = (ev[0].filter, ev[0].data);
        assert_eq!(filter, libc::EVFILT_WRITE);
        assert!(room > 0);
        kq.change(line.as_raw_fd(), true, false).unwrap();
        assert_eq!(kq.wait(&mut ev, 0).unwrap(), 0);
    }

    #[test]
    fn a_user_event_is_lit_once_per_trigger() {
        let kq = Kqueue::new().unwrap();
        kq.watch_user(7).unwrap();
        let mut ev = [empty(); 8];
        assert_eq!(kq.wait(&mut ev, 0).unwrap(), 0);
        let ring = kq.user_trigger(7);
        std::thread::spawn(move || ring.trigger().unwrap())
            .join()
            .unwrap();
        assert_eq!(kq.wait(&mut ev, 1000).unwrap(), 1);
        let (ident, filter) = (ev[0].ident, ev[0].filter);
        assert_eq!((ident, filter), (7, libc::EVFILT_USER));
        assert_eq!(kq.wait(&mut ev, 0).unwrap(), 0); // EV_CLEAR: dark again
    }

    #[test]
    fn level_tells_again_edge_tells_once() {
        for (edge, again) in [(false, 1), (true, 0)] {
            let kq = Kqueue::new().unwrap();
            let (mut talker, mut line) = pair();
            kq.watch(line.as_raw_fd(), edge).unwrap();
            talker.write_all(b"two lines\nin one go\n").unwrap();
            let mut ev = [empty(); 8];
            assert_eq!(kq.wait(&mut ev, 1000).unwrap(), 1);
            let mut half = [0u8; 10];
            line.read_exact(&mut half).unwrap(); // 10 of the 20 bytes
            assert_eq!(kq.wait(&mut ev, 100).unwrap(), again);
        }
    }
}
