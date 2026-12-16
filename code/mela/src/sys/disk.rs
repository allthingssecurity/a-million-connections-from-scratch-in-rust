//! Chapter 11: the plain fsync(2), which Rust's standard library does not
//! offer on the Mac: there `File::sync_all` and `sync_data` both call
//! `fcntl` with `F_FULLFSYNC` (Rust 1.100.1, library/std/src/sys/fs/unix.rs).
//! Apple's fsync(2) page says why the two differ: fsync "will flush all
//! data from the host to the drive", but "the drive itself may not
//! physically write the data ... for quite some time". mela uses this only
//! to measure that difference (`mela db --sync plain`).
#![allow(unsafe_code)]

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

/// fsync(2) on `f`, and nothing more.
pub fn plain_fsync(f: &File) -> io::Result<()> {
    // SAFETY: fsync takes a file descriptor, which `f` keeps open for the
    // length of the call; it touches no memory of ours.
    if unsafe { libc::fsync(f.as_raw_fd()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
