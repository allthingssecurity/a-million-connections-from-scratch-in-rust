//! setsockopt(2) and getsockopt(2) for the two sizes chapter 5 changes:
//! the kernel's room for a socket's bytes going out (SO_SNDBUF) and coming
//! in (SO_RCVBUF). Rust's standard library has no method for either.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::RawFd;

/// Which of the kernel's two rooms for a socket's bytes.
#[derive(Clone, Copy, Debug)]
pub enum Room {
    /// Bytes written by the program, not yet taken by the other end.
    Out,
    /// Bytes that have come in, not yet read by the program.
    In,
}

fn name(room: Room) -> libc::c_int {
    match room {
        Room::Out => libc::SO_SNDBUF,
        Room::In => libc::SO_RCVBUF,
    }
}

/// Asks the kernel to make a socket's room `bytes` big. The kernel may
/// round it, cap it, or (Linux, socket(7)) double it: `room` says what it
/// did.
pub fn set_room(fd: RawFd, room: Room, bytes: usize) -> io::Result<()> {
    let v = bytes as libc::c_int;
    // SAFETY: `v` is a live c_int and the length passed is its size; the
    // kernel copies it during the call and keeps no pointer to it.
    let r = unsafe {
        libc::setsockopt(
            fd,
            libc::SOL_SOCKET,
            name(room),
            (&v as *const libc::c_int).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// The size of a socket's room, as the kernel reports it.
pub fn room(fd: RawFd, room: Room) -> io::Result<usize> {
    let mut v: libc::c_int = 0;
    let mut len = size_of::<libc::c_int>() as libc::socklen_t;
    // SAFETY: `v` and `len` are live locals; the kernel writes at most
    // `len` bytes into `v` (the size of a c_int) and the new length into
    // `len`, during the call only.
    let r = unsafe {
        libc::getsockopt(
            fd,
            libc::SOL_SOCKET,
            name(room),
            (&mut v as *mut libc::c_int).cast(),
            &mut len,
        )
    };
    if r < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(v as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::os::fd::AsRawFd;

    #[test]
    fn the_room_can_be_made_smaller() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let phone = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let fd = phone.as_raw_fd();
        set_room(fd, Room::Out, 8192).unwrap();
        let out = room(fd, Room::Out).unwrap();
        // The Mac keeps 8,192; Linux doubles it (socket(7)).
        assert!(out == 8192 || out == 16384, "{out}");
        set_room(fd, Room::In, 8192).unwrap();
        assert!(room(fd, Room::In).unwrap() >= 8192);
    }
}
