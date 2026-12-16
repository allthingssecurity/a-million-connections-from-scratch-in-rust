//! Chapter 4: one way to wait for lit lines on both kernels, kqueue on the
//! Mac and epoll on Linux. The kernel keeps the list of lines we watch;
//! `wait` hands back only the ones that are lit.

use std::io;
use std::os::fd::RawFd;

#[cfg(target_os = "linux")]
use crate::sys::epoll::{self as kernel, Epoll as Lists};
#[cfg(target_os = "macos")]
use crate::sys::kqueue::{self as kernel, Kqueue as Lists};

/// The kernel's call this machine has: "kqueue" or "epoll".
#[cfg(target_os = "macos")]
pub const KERNEL: &str = "kqueue";
#[cfg(target_os = "linux")]
pub const KERNEL: &str = "epoll";

/// When the kernel says a line is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trigger {
    /// The lamp: on every wait, for as long as bytes are waiting.
    Level,
    /// The drop: once, when bytes arrive; again only when more arrive.
    Edge,
}

/// One lit line, as `wait` hands it back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lit {
    pub fd: RawFd,
    /// Bytes waiting to be read (calls waiting, on a listening socket).
    /// kqueue says; epoll does not.
    pub waiting: Option<usize>,
    /// Chapter 5: lit because there is something to read (or a hang-up).
    pub read: bool,
    /// Chapter 5: lit because the kernel has room for bytes going out
    /// (only when asked for, with `change`).
    pub write: bool,
    /// How much room, in bytes. kqueue says; epoll does not.
    pub room: Option<usize>,
    /// Chapter 7: lit because another thread woke the loop (`waker.rs`),
    /// not because of a phone.
    pub wake: bool,
}

/// The kernel's lists, and room for the lit lines one wait hands back.
pub struct Poller {
    lists: Lists,
    lit: Vec<kernel::Event>,
    /// Chapter 7: the descriptor another thread writes to, to wake us.
    wake_fd: Option<RawFd>,
}

/// Chapter 7: the number mela gives kqueue's user event (EVFILT_USER). It
/// is not a file descriptor: user events have numbers of their own.
#[cfg(target_os = "macos")]
pub const USER_EVENT: usize = 0x6d65_6c61; // "mela" in ASCII

impl Poller {
    /// `room`: the most lit lines one wait hands back; the rest come on
    /// the next wait.
    pub fn new(room: usize) -> io::Result<Poller> {
        Ok(Poller {
            lists: Lists::new()?,
            lit: vec![kernel::empty(); room],
            wake_fd: None,
        })
    }

    /// Chapter 7: watches `fd`, the loop's end of a pipe or an eventfd,
    /// and marks it lit as a wake-up from now on.
    pub fn watch_wake(&mut self, fd: RawFd) -> io::Result<()> {
        self.watch(fd, Trigger::Level)?;
        self.wake_fd = Some(fd);
        Ok(())
    }

    /// Chapter 7: kqueue's user event, and what another thread needs to
    /// make it lit.
    #[cfg(target_os = "macos")]
    pub fn watch_user(&self) -> io::Result<kernel::UserTrigger> {
        self.lists.watch_user(USER_EVENT)?;
        Ok(self.lists.user_trigger(USER_EVENT))
    }

    /// Puts a line on the list the kernel watches. A line leaves it by
    /// itself when its socket is closed.
    pub fn watch(&self, fd: RawFd, trigger: Trigger) -> io::Result<()> {
        self.lists.watch(fd, trigger == Trigger::Edge)
    }

    /// Chapter 15: a listening socket shared with other loops, lit in
    /// only one of them for each call (Linux's EPOLLEXCLUSIVE).
    #[cfg(target_os = "linux")]
    pub fn watch_exclusive(&self, fd: RawFd) -> io::Result<()> {
        self.lists.watch_exclusive(fd)
    }

    /// Chapter 8: puts a line on the list for both, something to read and
    /// room to write, edge-triggered, once and for good.
    pub fn watch_both(&self, fd: RawFd) -> io::Result<()> {
        self.lists.watch_both(fd)
    }

    /// Chapter 5: what to watch a line for from now on: something to read,
    /// room to write, both or neither (level-triggered).
    pub fn change(&self, fd: RawFd, read: bool, write: bool) -> io::Result<()> {
        self.lists.change(fd, read, write)
    }

    /// Sleeps until at least one watched line is lit (or `timeout_ms`
    /// passes), and returns how many are; `lit(i)` says which.
    pub fn wait(&mut self, timeout_ms: i32) -> io::Result<usize> {
        self.lists.wait(&mut self.lit, timeout_ms)
    }

    /// The `i`th lit line of the last wait.
    #[cfg(target_os = "macos")]
    pub fn lit(&self, i: usize) -> Lit {
        let e = self.lit[i]; // a copy: the Mac's kevent is a packed struct
        let (fd, data, filter) = (e.ident, e.data, e.filter);
        if filter == libc::EVFILT_USER {
            return Lit {
                fd: -1,
                waiting: None,
                read: false,
                write: false,
                room: None,
                wake: true,
            };
        }
        let write = filter == libc::EVFILT_WRITE;
        let data = Some(data as usize);
        Lit {
            fd: fd as RawFd,
            waiting: if write { None } else { data },
            read: !write,
            write,
            room: if write { data } else { None },
            wake: self.wake_fd == Some(fd as RawFd),
        }
    }

    /// The `i`th lit line of the last wait.
    #[cfg(target_os = "linux")]
    pub fn lit(&self, i: usize) -> Lit {
        let fd = self.lit[i].u64; // a copy: on x86-64 the struct is packed
        let what = self.lit[i].events;
        let read = (libc::EPOLLIN
            | libc::EPOLLRDHUP
            | libc::EPOLLHUP
            | libc::EPOLLERR) as u32;
        Lit {
            fd: fd as RawFd,
            waiting: None,
            read: what & read != 0,
            write: what & libc::EPOLLOUT as u32 != 0,
            room: None,
            wake: self.wake_fd == Some(fd as RawFd),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::os::fd::AsRawFd;

    #[test]
    fn a_hundred_quiet_lines_and_one_lit() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut poller = Poller::new(16).unwrap();
        let mut keep = Vec::new();
        for _ in 0..101 {
            let phone = TcpStream::connect(l.local_addr().unwrap()).unwrap();
            let (line, _) = l.accept().unwrap();
            poller.watch(line.as_raw_fd(), Trigger::Level).unwrap();
            keep.push((phone, line));
        }
        assert_eq!(poller.wait(0).unwrap(), 0);
        keep[57].0.write_all(b"ghat 3\n").unwrap();
        assert_eq!(poller.wait(1000).unwrap(), 1);
        assert_eq!(poller.lit(0).fd, keep[57].1.as_raw_fd());
        if cfg!(target_os = "macos") {
            assert_eq!(poller.lit(0).waiting, Some(7));
        }
    }

    #[test]
    fn a_file_has_no_lamp() {
        let path = std::env::temp_dir()
            .join(format!("mela-poller-test-{}", std::process::id()));
        File::create(&path).unwrap().write_all(&[7u8; 92]).unwrap();
        let f = File::open(&path).unwrap();
        let mut poller = Poller::new(4).unwrap();
        let watched = poller.watch(f.as_raw_fd(), Trigger::Level);
        if cfg!(target_os = "linux") {
            // epoll_ctl(2): EPERM, "fd refers to ... a regular file".
            assert_eq!(watched.unwrap_err().raw_os_error(), Some(libc::EPERM));
        } else {
            // kqueue: lit at once, with the bytes to the end of the file,
            // whether reading them would wait for the disk or not.
            watched.unwrap();
            assert_eq!(poller.wait(0).unwrap(), 1);
            assert_eq!(poller.lit(0).waiting, Some(92));
        }
        std::fs::remove_file(path).unwrap();
    }
}
