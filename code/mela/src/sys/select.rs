//! select(2): one bit per file descriptor. Bit 4 set in the set we hand
//! in means "watch file descriptor 4"; bit 4 still set when the call
//! returns means "4 is lit". C programs use the type `fd_set`, which holds
//! FD_SETSIZE bits: 1,024, so file descriptors 0 to 1,023.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::RawFd;

/// The bits in C's `fd_set`: 1,024 on macOS and on Linux.
pub const FD_SETSIZE: usize = libc::FD_SETSIZE;

/// A set of file descriptors, one bit each, in words of 64 bits laid out
/// the way the kernel reads an `fd_set`. `FdSet::new(FD_SETSIZE)` is C's
/// own 128-byte `fd_set`; a bigger size is Karan's bigger set.
pub struct FdSet {
    words: Vec<u64>,
}

impl FdSet {
    pub fn new(bits: usize) -> Self {
        FdSet {
            words: vec![0; bits.div_ceil(64)],
        }
    }

    /// How many file descriptors the set has a bit for.
    pub fn bits(&self) -> usize {
        self.words.len() * 64
    }

    /// Sets the bit for `fd`. Returns false, and sets nothing, if the set
    /// has no bit for it.
    pub fn insert(&mut self, fd: RawFd) -> bool {
        let fd = fd as usize;
        match self.words.get_mut(fd / 64) {
            Some(w) => {
                *w |= 1 << (fd % 64);
                true
            }
            None => false,
        }
    }

    pub fn contains(&self, fd: RawFd) -> bool {
        let fd = fd as usize;
        self.words
            .get(fd / 64)
            .is_some_and(|w| w & (1 << (fd % 64)) != 0)
    }

    pub fn clear(&mut self) {
        self.words.fill(0);
    }
}

/// Waits until a file descriptor below `nfds` whose bit is set in `read`
/// has something to read. On return, only the lit ones keep their bit.
/// `nfds` is the highest file descriptor in the set plus one.
pub fn select(nfds: usize, read: &mut FdSet) -> io::Result<usize> {
    if nfds > read.bits() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{nfds} file descriptors, a set of {}", read.bits()),
        ));
    }
    // SAFETY: the kernel reads and writes the first `nfds` bits of the
    // set, and the check above makes sure the set holds at least that
    // many, in words of the kernel's own layout. The other two sets and
    // the timeout are null: no writes, no exceptions, wait as long as it
    // takes.
    let n = unsafe {
        libc::select(
            nfds as libc::c_int,
            read.words.as_mut_ptr().cast::<libc::fd_set>(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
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

    #[test]
    fn c_fd_set_is_128_bytes_1024_bits() {
        assert_eq!(std::mem::size_of::<libc::fd_set>(), 128);
        assert_eq!(FD_SETSIZE, 1024);
        assert_eq!(FdSet::new(FD_SETSIZE).bits(), 1024);
    }

    #[test]
    fn fd_1023_fits_and_1024_does_not() {
        let mut s = FdSet::new(FD_SETSIZE);
        assert!(s.insert(1023));
        assert!(s.contains(1023));
        assert!(!s.insert(1024));
        assert!(!s.contains(1024));
    }

    #[test]
    fn a_bit_is_its_fd() {
        // File descriptors 3, 4 and 5 are bits 3, 4 and 5 of the first
        // byte: 0b0011_1000, 56.
        let mut s = FdSet::new(FD_SETSIZE);
        for fd in [3, 4, 5] {
            s.insert(fd);
        }
        assert_eq!(s.words[0], 56);
    }
}
