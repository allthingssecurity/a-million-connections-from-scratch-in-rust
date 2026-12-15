//! poll(2): hand the kernel a list of lines, one `pollfd` each, and wait
//! until at least one of them is lit. The kernel looks at every entry on
//! every call and marks the lit ones in their `revents`.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::RawFd;

pub use libc::{POLLIN, pollfd};

/// One entry of the list: watch `fd` for "something to read".
pub fn line(fd: RawFd) -> pollfd {
    pollfd {
        fd,
        events: POLLIN,
        revents: 0,
    }
}

/// Waits until a line in `lines` is lit, or `timeout_ms` passes (-1: wait
/// as long as it takes; 0: do not wait at all). Returns how many are lit.
pub fn poll(lines: &mut [pollfd], timeout_ms: i32) -> io::Result<usize> {
    // SAFETY: `lines` is a live, writable slice of `lines.len()` pollfd
    // structs, the layout poll(2) expects; the kernel reads them and
    // writes only their `revents` fields, and only during this call.
    let n = unsafe {
        libc::poll(lines.as_mut_ptr(), lines.len() as libc::nfds_t, timeout_ms)
    };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};
    use std::os::fd::AsRawFd;

    #[test]
    fn a_pollfd_is_8_bytes() {
        // fd (4 bytes), events (2), revents (2): fixed by poll(2).
        assert_eq!(std::mem::size_of::<pollfd>(), 8);
    }

    #[test]
    fn a_quiet_line_stays_dark_and_a_line_with_bytes_lights() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut phone = TcpStream::connect(l.local_addr().unwrap()).unwrap();
        let (line_a, _) = l.accept().unwrap();
        let mut lines = [line(line_a.as_raw_fd())];
        assert_eq!(poll(&mut lines, 0).unwrap(), 0);
        assert_eq!(lines[0].revents, 0);
        phone.write_all(b"hello\n").unwrap();
        assert_eq!(poll(&mut lines, 1000).unwrap(), 1);
        assert_ne!(lines[0].revents & POLLIN, 0);
    }
}
