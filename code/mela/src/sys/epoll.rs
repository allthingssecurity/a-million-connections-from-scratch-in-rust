//! epoll(7) on Linux: the kernel keeps the interest list, the lines we
//! asked it to watch, and the ready list, the ones that are lit. Three
//! calls: epoll_create1 makes the lists, epoll_ctl adds a line, epoll_wait
//! waits and hands back only the lit lines.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

/// One entry the kernel hands back: what it found, and the number we gave
/// it for the line (here the line's file descriptor).
pub type Event = libc::epoll_event;

/// An epoll instance: a file descriptor that names the kernel's lists.
pub struct Epoll {
    ep: OwnedFd,
}

impl Epoll {
    pub fn new() -> io::Result<Epoll> {
        // SAFETY: epoll_create1 takes one flag; it returns a new file
        // descriptor, or -1.
        let fd = unsafe { libc::epoll_create1(libc::EPOLL_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is a new descriptor that nothing else owns.
        Ok(Epoll {
            ep: unsafe { OwnedFd::from_raw_fd(fd) },
        })
    }

    /// Puts `fd` on the interest list: tell me when it has something to
    /// read. `edge`: EPOLLET, tell me when more arrives, not while it
    /// waits.
    pub fn watch(&self, fd: RawFd, edge: bool) -> io::Result<()> {
        let events = libc::EPOLLIN | if edge { libc::EPOLLET } else { 0 };
        let mut ev = libc::epoll_event {
            events: events as u32,
            u64: fd as u64,
        };
        // SAFETY: `ev` is a live local; the kernel copies it and keeps no
        // pointer to it.
        let r = unsafe {
            libc::epoll_ctl(
                self.ep.as_raw_fd(),
                libc::EPOLL_CTL_ADD,
                fd,
                &mut ev,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Chapter 15: puts a listening socket that other epoll instances
    /// watch too on this one's interest list, edge-triggered, with
    /// EPOLLEXCLUSIVE: epoll_ctl(2), "one or more of the epoll file
    /// descriptors will receive an event", not every one of them.
    pub fn watch_exclusive(&self, fd: RawFd) -> io::Result<()> {
        let events = libc::EPOLLIN | libc::EPOLLET | libc::EPOLLEXCLUSIVE;
        let mut ev = libc::epoll_event {
            events: events as u32,
            u64: fd as u64,
        };
        // SAFETY: `ev` is a live local; the kernel copies it and keeps no
        // pointer to it.
        let r = unsafe {
            libc::epoll_ctl(
                self.ep.as_raw_fd(),
                libc::EPOLL_CTL_ADD,
                fd,
                &mut ev,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Chapter 8: puts `fd` on the interest list for both, something to
    /// read and room to write, once and for good, edge-triggered (EPOLLET):
    /// the library's way, and mio's. EPOLLRDHUP: the far end hung up.
    pub fn watch_both(&self, fd: RawFd) -> io::Result<()> {
        let events =
            libc::EPOLLIN | libc::EPOLLOUT | libc::EPOLLRDHUP | libc::EPOLLET;
        let mut ev = libc::epoll_event {
            events: events as u32,
            u64: fd as u64,
        };
        // SAFETY: `ev` is a live local; the kernel copies it and keeps no
        // pointer to it.
        let r = unsafe {
            libc::epoll_ctl(
                self.ep.as_raw_fd(),
                libc::EPOLL_CTL_ADD,
                fd,
                &mut ev,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Chapter 5: what to watch `fd` for from now on: something to read
    /// (EPOLLIN), room to write (EPOLLOUT), both or neither. The line stays
    /// on the interest list either way (EPOLL_CTL_MOD).
    pub fn change(&self, fd: RawFd, read: bool, write: bool) -> io::Result<()> {
        let events = if read { libc::EPOLLIN } else { 0 }
            | if write { libc::EPOLLOUT } else { 0 };
        let mut ev = libc::epoll_event {
            events: events as u32,
            u64: fd as u64,
        };
        // SAFETY: `ev` is a live local; the kernel copies it and keeps no
        // pointer to it.
        let r = unsafe {
            libc::epoll_ctl(
                self.ep.as_raw_fd(),
                libc::EPOLL_CTL_MOD,
                fd,
                &mut ev,
            )
        };
        if r < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Waits until a line on the interest list is lit, or `timeout_ms`
    /// passes (-1: as long as it takes; 0: do not wait). Fills `events`
    /// from the ready list, at most `events.len()`, and returns how many.
    /// On arm64 the system call is epoll_pwait: there is no epoll_wait.
    pub fn wait(
        &self,
        events: &mut [Event],
        timeout_ms: i32,
    ) -> io::Result<usize> {
        // SAFETY: `events` is a live, writable slice; the kernel writes at
        // most `events.len()` entries into it, during this call only.
        let n = unsafe {
            libc::epoll_wait(
                self.ep.as_raw_fd(),
                events.as_mut_ptr(),
                events.len() as libc::c_int,
                timeout_ms,
            )
        };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(n as usize)
    }
}

/// A blank entry, for the list the kernel fills.
pub fn empty() -> Event {
    libc::epoll_event { events: 0, u64: 0 }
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
    fn only_the_lit_line_comes_back() {
        let ep = Epoll::new().unwrap();
        let (_quiet, a) = pair();
        let (mut talker, b) = pair();
        ep.watch(a.as_raw_fd(), false).unwrap();
        ep.watch(b.as_raw_fd(), false).unwrap();
        let mut ev = [empty(); 8];
        assert_eq!(ep.wait(&mut ev, 0).unwrap(), 0);
        talker.write_all(b"hello\n").unwrap();
        assert_eq!(ep.wait(&mut ev, 1000).unwrap(), 1);
        let (what, fd) = (ev[0].events, ev[0].u64);
        assert_eq!(fd, b.as_raw_fd() as u64);
        assert_ne!(what & libc::EPOLLIN as u32, 0);
    }

    #[test]
    fn room_to_write_is_handed_back_only_when_asked_for() {
        let ep = Epoll::new().unwrap();
        let (_phone, line) = pair();
        ep.watch(line.as_raw_fd(), false).unwrap();
        let mut ev = [empty(); 8];
        assert_eq!(ep.wait(&mut ev, 0).unwrap(), 0); // silent: nothing lit
        ep.change(line.as_raw_fd(), true, true).unwrap();
        assert_eq!(ep.wait(&mut ev, 0).unwrap(), 1); // room to write, at once
        let what = ev[0].events;
        assert_ne!(what & libc::EPOLLOUT as u32, 0);
        ep.change(line.as_raw_fd(), true, false).unwrap();
        assert_eq!(ep.wait(&mut ev, 0).unwrap(), 0);
    }

    #[test]
    fn level_tells_again_edge_tells_once() {
        for (edge, again) in [(false, 1), (true, 0)] {
            let ep = Epoll::new().unwrap();
            let (mut talker, mut line) = pair();
            ep.watch(line.as_raw_fd(), edge).unwrap();
            talker.write_all(b"two lines\nin one go\n").unwrap();
            let mut ev = [empty(); 8];
            assert_eq!(ep.wait(&mut ev, 1000).unwrap(), 1);
            let mut half = [0u8; 10];
            line.read_exact(&mut half).unwrap(); // 10 of the 20 bytes
            assert_eq!(ep.wait(&mut ev, 100).unwrap(), again);
        }
    }
}
