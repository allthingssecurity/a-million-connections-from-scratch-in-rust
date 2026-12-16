//! Chapter 7: the kernel's pieces for waking the loop from another thread.
//! A pipe (both kernels): two file descriptors, bytes written into one come
//! out of the other, and the loop watches the reading end like any phone's
//! line. An eventfd (Linux only): one file descriptor holding an 8-byte
//! counter, eventfd(2). kqueue's own way, EVFILT_USER, needs no file
//! descriptor at all and lives in `kqueue.rs`.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::{FromRawFd, OwnedFd, RawFd};

/// A pipe whose two ends never wait (O_NONBLOCK) and are closed in any
/// program this one starts (close-on-exec): (reading end, writing end).
pub fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [-1 as RawFd; 2];
    // SAFETY: `fds` is a live array of two descriptors; pipe(2) writes
    // exactly two into it, or nothing and returns -1.
    if unsafe { libc::pipe(fds.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors are new, and nothing else owns them.
    let ends =
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
    for fd in fds {
        never_wait(fd)?;
        // SAFETY: fcntl with F_SETFD and a flag takes no pointer.
        if unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(ends)
}

/// Sets O_NONBLOCK on `fd`: a read with nothing there, or a write with no
/// room, returns "not now" (EAGAIN, chapter 2) instead of waiting.
fn never_wait(fd: RawFd) -> io::Result<()> {
    // SAFETY: fcntl with F_GETFL takes no pointer and returns the flags.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    // SAFETY: as above, F_SETFL with an integer.
    if flags < 0
        || unsafe { libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) }
            < 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// An eventfd, eventfd(2): a counter the kernel keeps, starting at 0. A
/// write of 8 bytes adds to it; a read returns it and sets it back to 0;
/// the loop sees it lit while it is not 0.
#[cfg(target_os = "linux")]
pub fn eventfd() -> io::Result<OwnedFd> {
    // SAFETY: eventfd takes a number and flags; it returns a new file
    // descriptor, or -1.
    let fd =
        unsafe { libc::eventfd(0, libc::EFD_NONBLOCK | libc::EFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a new descriptor that nothing else owns.
    Ok(unsafe { OwnedFd::from_raw_fd(fd) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::{ErrorKind, Read, Write};

    #[test]
    fn a_byte_in_one_end_comes_out_of_the_other() {
        let (r, w) = pipe().unwrap();
        let (mut r, mut w) = (File::from(r), File::from(w));
        let mut b = [0u8; 8];
        // Nothing written yet: "not now", not a wait.
        let e = r.read(&mut b).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::WouldBlock);
        assert_eq!(w.write(&[1]).unwrap(), 1);
        assert_eq!(r.read(&mut b).unwrap(), 1);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_eventfd_adds_up_and_reads_back_to_zero() {
        let mut e = File::from(eventfd().unwrap());
        e.write_all(&1u64.to_ne_bytes()).unwrap();
        e.write_all(&1u64.to_ne_bytes()).unwrap();
        let mut b = [0u8; 8];
        assert_eq!(e.read(&mut b).unwrap(), 8);
        assert_eq!(u64::from_ne_bytes(b), 2); // two wakes, one read
        let again = e.read(&mut b).unwrap_err();
        assert_eq!(again.kind(), ErrorKind::WouldBlock);
    }
}
