//! Chapter 10: a call placed from a chosen address of this machine.
//! connect(2) picks the caller's address and port by itself, and one
//! address has at most 64,512 ports to call one server port from (the
//! lab's port range, 1024 to 65535). Linux answers on every address from
//! 127.0.0.1 to 127.255.255.254, so Chetan's tool spreads 100,000 phones
//! over the lab's 127.1.0.x addresses: bind(2) to one of them, then
//! connect(2). Rust's standard library cannot bind a socket before it
//! connects.
//!
//! And the other end: Rust's `TcpListener::bind` asks listen(2) for a
//! queue of 128 calls answered by the kernel but not yet accepted. When
//! 100,000 phones call at once the queue overflows, and a phone whose call
//! was dropped tries again only a second later. `waiting_room` calls
//! listen(2) again with a longer queue; the kernel caps it at its own
//! limit (`net.core.somaxconn`, 65,535 in the lab VM; `kern.ipc.somaxconn`
//! on the Mac).
#![allow(unsafe_code)]

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, FromRawFd};

/// Lets up to `calls` answered calls wait for `accept` on `l`.
pub fn waiting_room(l: &TcpListener, calls: i32) -> io::Result<()> {
    // SAFETY: listen takes a descriptor and an integer; `l` owns a live
    // listening socket, and calling listen again only changes its queue.
    if unsafe { libc::listen(l.as_raw_fd(), calls) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// A `sockaddr_in` for `a`: the family, the port and the address, both in
/// network byte order (the biggest byte first).
fn sockaddr(a: SocketAddrV4) -> libc::sockaddr_in {
    // SAFETY: sockaddr_in is plain integers, for which all zeroes is a
    // valid value (and the padding must be zero).
    let mut s: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    #[cfg(target_os = "macos")]
    {
        s.sin_len = size_of::<libc::sockaddr_in>() as u8;
    }
    s.sin_family = libc::AF_INET as libc::sa_family_t;
    s.sin_port = a.port().to_be();
    s.sin_addr = libc::in_addr {
        s_addr: u32::from_ne_bytes(a.ip().octets()),
    };
    s
}

/// Calls `to` from address `from` (port chosen by the kernel), waiting
/// until the call is answered, like `TcpStream::connect`.
pub fn connect_from(from: Ipv4Addr, to: SocketAddrV4) -> io::Result<TcpStream> {
    // SAFETY: socket takes three integers and returns a new descriptor or
    // -1; it touches no memory of ours.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a new socket that nothing else owns; the TcpStream
    // takes it over and closes it when dropped, also on the errors below.
    let line = unsafe { TcpStream::from_raw_fd(fd) };
    let at = |a: &libc::sockaddr_in| {
        (a as *const libc::sockaddr_in).cast::<libc::sockaddr>()
    };
    let len = size_of::<libc::sockaddr_in>() as libc::socklen_t;
    let here = sockaddr(SocketAddrV4::new(from, 0));
    // SAFETY: `here` is a live sockaddr_in and `len` its size; the kernel
    // copies it during the call.
    if unsafe { libc::bind(fd, at(&here), len) } < 0 {
        return Err(io::Error::last_os_error());
    }
    let there = sockaddr(to);
    loop {
        // SAFETY: as for bind: a live sockaddr_in, copied during the call.
        if unsafe { libc::connect(fd, at(&there), len) } == 0 {
            return Ok(line);
        }
        let e = io::Error::last_os_error();
        if e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn a_call_from_a_chosen_address() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let std::net::SocketAddr::V4(to) = l.local_addr().unwrap() else {
            panic!("not IPv4")
        };
        let mut phone = connect_from(Ipv4Addr::LOCALHOST, to).unwrap();
        let (mut desk, from) = l.accept().unwrap();
        assert_eq!(from, phone.local_addr().unwrap());
        assert_eq!(from.ip(), Ipv4Addr::LOCALHOST);
        phone.write_all(b"ok").unwrap();
        let mut two = [0u8; 2];
        desk.read_exact(&mut two).unwrap();
        assert_eq!(&two, b"ok");
    }

    #[test]
    fn a_longer_waiting_room_still_answers() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        waiting_room(&l, 65535).unwrap();
        let to = l.local_addr().unwrap();
        let _phone = TcpStream::connect(to).unwrap();
        assert!(l.accept().is_ok());
    }
}
