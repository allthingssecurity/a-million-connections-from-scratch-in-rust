//! The program's own resident memory, read from the kernel without
//! starting `ps` (which would cost the server a process start a second):
//! proc_pidinfo(PROC_PIDTASKINFO) on the Mac, /proc/self/statm on Linux.
//! Both give the same number `ps` prints as RSS. Chapter 10 adds the most
//! it has been since the program started, from getrusage(2).
#![allow(unsafe_code)]

use std::io;

/// This process's resident memory, in KiB.
#[cfg(target_os = "macos")]
pub fn resident_kib() -> io::Result<u64> {
    // SAFETY: proc_taskinfo is plain integers, for which all zeroes is a
    // valid value.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: `info` is a live, writable proc_taskinfo and `size` is its
    // size; the kernel writes at most `size` bytes into it, during the call.
    let n = unsafe {
        libc::proc_pidinfo(
            std::process::id() as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    if n != size {
        return Err(io::Error::last_os_error());
    }
    Ok(info.pti_resident_size / 1024)
}

/// This process's resident memory, in KiB.
#[cfg(target_os = "linux")]
pub fn resident_kib() -> io::Result<u64> {
    // statm: sizes in pages; the second is the resident size (proc(5)).
    let statm = std::fs::read_to_string("/proc/self/statm")?;
    let pages: u64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|w| w.parse().ok())
        .ok_or_else(|| io::Error::other("statm: no resident size"))?;
    // SAFETY: sysconf takes a constant and returns a number; it touches no
    // memory of ours.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    Ok(pages * page / 1024)
}

/// Chapter 10: the most resident memory this process has had, in KiB
/// (getrusage's ru_maxrss: bytes on the Mac, KiB on Linux).
pub fn peak_kib() -> io::Result<u64> {
    // SAFETY: rusage is plain integers, for which all zeroes is a valid
    // value.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `u` is a live, writable rusage for the length of the call;
    // the kernel keeps no pointer to it.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let most = u.ru_maxrss as u64;
    Ok(if cfg!(target_os = "macos") {
        most / 1024
    } else {
        most
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_what_ps_says() {
        let ours = resident_kib().unwrap();
        let ps = crate::echo::own_memory_kib().unwrap().0;
        // The two readings are a moment apart: within a quarter.
        assert!(ours * 4 >= ps * 3 && ours * 3 <= ps * 4, "{ours} {ps}");
    }

    #[test]
    fn the_peak_is_at_least_now() {
        let now = resident_kib().unwrap();
        assert!(peak_kib().unwrap() * 4 >= now * 3, "{now}");
    }
}
