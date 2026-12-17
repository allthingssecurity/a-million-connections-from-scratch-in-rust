//! Chapter 16: the limits a program meets on its way to a million lines.
//! getrlimit(2) gives this process's limit on open files, the soft one
//! (what it may use now) and the hard one (how far it may raise the soft
//! one without being root). On the Mac, sysctlbyname(3) reads the
//! kernel's own settings (`kern.maxfilesperproc` and the rest), which
//! Linux keeps as files under /proc/sys instead (`limits.rs` reads those).
#![allow(unsafe_code)]

use std::io;

/// This process's limit on open files: (soft, hard). `None` stands for
/// "no limit" (RLIM_INFINITY).
pub fn open_files() -> io::Result<(Option<u64>, Option<u64>)> {
    // SAFETY: rlimit is two integers, for which all zeroes is a valid
    // value.
    let mut r: libc::rlimit = unsafe { std::mem::zeroed() };
    // SAFETY: `r` is a live, writable rlimit for the length of the call;
    // the kernel keeps no pointer to it.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // rlim_t is a u64 on both the Mac and 64-bit Linux.
    let some = |v: libc::rlim_t| {
        if v == libc::RLIM_INFINITY {
            None
        } else {
            Some(v)
        }
    };
    Ok((some(r.rlim_cur), some(r.rlim_max)))
}

/// The size of one page of memory, in bytes: the unit of the kernel's
/// `tcp_mem` (4,096 in the lab VM).
pub fn page_bytes() -> u64 {
    // SAFETY: sysconf takes a constant and returns a number; it touches no
    // memory of ours.
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as u64 }
}

/// The Mac: one of the kernel's settings that is a number, by its name
/// (`kern.maxfilesperproc`), as `sysctl -n` prints it.
#[cfg(target_os = "macos")]
pub fn sysctl_number(name: &str) -> io::Result<i64> {
    let c = std::ffi::CString::new(name)
        .map_err(|_| io::Error::other("a name with a 0 byte"))?;
    let mut buf = [0u8; 8];
    let mut len: libc::size_t = buf.len();
    // SAFETY: `c` is a live string ending in 0; `buf` is live and writable
    // for `len` bytes, and the kernel writes at most `len` of them and
    // says in `len` how many it wrote. Nothing is kept after the call.
    let r = unsafe {
        libc::sysctlbyname(
            c.as_ptr(),
            buf.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    // The kernel's settings here are 4-byte or 8-byte numbers.
    match len {
        4 => Ok(i32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as i64),
        8 => Ok(i64::from_ne_bytes(buf)),
        n => Err(io::Error::other(format!("{name}: {n} bytes"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_soft_limit_is_not_above_the_hard_one() {
        let (soft, hard) = open_files().unwrap();
        if let (Some(s), Some(h)) = (soft, hard) {
            assert!(s <= h);
        }
        assert!(soft.is_none_or(|s| s >= 3), "stdin, stdout, stderr");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_says_how_many_files_one_program_may_open() {
        let n = sysctl_number("kern.maxfilesperproc").unwrap();
        assert!(n > 0);
        assert!(sysctl_number("no.such.setting").is_err());
    }
}
