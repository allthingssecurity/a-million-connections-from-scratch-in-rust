//! The program's own resident memory, read from the kernel without
//! starting `ps` (which would cost the server a process start a second):
//! proc_pidinfo(PROC_PIDTASKINFO) on the Mac, /proc/self/statm on Linux.
//! Both give the same number `ps` prints as RSS. Chapter 10 adds the most
//! it has been since the program started, from getrusage(2). Chapter 12
//! reads another program of the same user the same way, with its CPU time
//! and its threads: what `ps` prints, without starting `ps`.
#![allow(unsafe_code)]

use std::io;
use std::time::Duration;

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

/// Chapter 12: another process, as `ps` sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Process {
    pub resident_kib: u64,
    /// User and system time together, since the process started.
    pub cpu: Duration,
    pub threads: u64,
}

/// Process `pid`'s resident memory, CPU time and threads (the Mac). A
/// user may read their own processes without administrator rights.
/// (libc marks mach_timebase_info deprecated, in favour of another crate;
/// mela keeps to libc.)
#[cfg(target_os = "macos")]
#[allow(deprecated)]
pub fn of_process(pid: u32) -> io::Result<Process> {
    // SAFETY: as in resident_kib: plain integers, all zeroes valid.
    let mut info: libc::proc_taskinfo = unsafe { std::mem::zeroed() };
    let size = size_of::<libc::proc_taskinfo>() as libc::c_int;
    // SAFETY: as in resident_kib, for another process number; the kernel
    // checks that the process is ours and writes at most `size` bytes.
    let n = unsafe {
        libc::proc_pidinfo(
            pid as libc::c_int,
            libc::PROC_PIDTASKINFO,
            0,
            (&mut info as *mut libc::proc_taskinfo).cast(),
            size,
        )
    };
    if n != size {
        return Err(io::Error::last_os_error());
    }
    // The times are in the machine's clock ticks; mach_timebase_info says
    // how many nanoseconds a tick is (numer / denom: 125 / 3 on Apple
    // silicon, a tick of 41.67 ns).
    // SAFETY: plain integers, all zeroes valid; the call fills them in.
    let mut tb: libc::mach_timebase_info = unsafe { std::mem::zeroed() };
    // SAFETY: `tb` is a live, writable struct for the length of the call.
    if unsafe { libc::mach_timebase_info(&mut tb) } != 0 || tb.denom == 0 {
        return Err(io::Error::other("mach_timebase_info"));
    }
    let ticks = info.pti_total_user + info.pti_total_system;
    let ns = ticks as u128 * tb.numer as u128 / tb.denom as u128;
    Ok(Process {
        resident_kib: info.pti_resident_size / 1024,
        cpu: Duration::from_nanos(ns as u64),
        threads: info.pti_threadnum.max(0) as u64,
    })
}

/// Process `pid`'s resident memory, CPU time and threads (Linux), from
/// /proc/PID/statm, /proc/PID/stat and its fields as proc(5) numbers them.
#[cfg(target_os = "linux")]
pub fn of_process(pid: u32) -> io::Result<Process> {
    let statm = std::fs::read_to_string(format!("/proc/{pid}/statm"))?;
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let bad = || io::Error::other("/proc: a field missing");
    let pages: u64 = statm
        .split_whitespace()
        .nth(1)
        .and_then(|w| w.parse().ok())
        .ok_or_else(bad)?;
    // The program's name, field 2, is in brackets and may hold spaces:
    // count the fields after the last ')', which is field 3.
    let rest = stat.rsplit_once(')').ok_or_else(bad)?.1;
    let f: Vec<u64> = rest
        .split_whitespace()
        .map(|w| w.parse().unwrap_or(0))
        .collect();
    let field = |n: usize| f.get(n - 3).copied().ok_or_else(bad);
    let ticks = field(14)? + field(15)?; // utime + stime
    // SAFETY: sysconf takes a constant and returns a number; it touches no
    // memory of ours.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
    // SAFETY: as above.
    let hz = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as u64;
    Ok(Process {
        resident_kib: pages * page / 1024,
        cpu: Duration::from_micros(ticks * 1_000_000 / hz),
        threads: field(20)?,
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
    fn another_process_reads_like_our_own() {
        let me = of_process(std::process::id()).unwrap();
        let ours = resident_kib().unwrap();
        assert!(me.resident_kib * 4 >= ours * 3, "{me:?} {ours}");
        assert!(me.threads >= 1, "{me:?}");
    }

    #[test]
    fn the_peak_is_at_least_now() {
        let now = resident_kib().unwrap();
        assert!(peak_kib().unwrap() * 4 >= now * 3, "{now}");
    }
}
