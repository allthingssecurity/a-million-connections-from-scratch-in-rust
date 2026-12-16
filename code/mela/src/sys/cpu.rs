//! getrusage(2): the CPU time this program has used so far, split the way
//! the kernel counts it: time running our own code (user) and time inside
//! the kernel, in system calls on our behalf (system).
#![allow(unsafe_code)]

use std::io;
use std::time::Duration;

/// This process's CPU time so far: (user, system).
pub fn own_cpu() -> io::Result<(Duration, Duration)> {
    // SAFETY: rusage is plain integers, for which all zeroes is a valid
    // value; getrusage writes one whole rusage into the struct we pass and
    // keeps no pointer to it.
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `u` is a live, writable rusage for the length of the call.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let t = |tv: libc::timeval| {
        Duration::from_secs(tv.tv_sec as u64)
            + Duration::from_micros(tv.tv_usec as u64)
    };
    Ok((t(u.ru_utime), t(u.ru_stime)))
}

/// Chapter 11: the CPU time of the thread that calls it (the loop's own,
/// when the loop calls it), from clock_gettime(2) with
/// CLOCK_THREAD_CPUTIME_ID, which Linux and the Mac both have.
pub fn thread_cpu() -> io::Result<Duration> {
    // SAFETY: timespec is plain integers, for which all zeroes is valid.
    let mut ts: libc::timespec = unsafe { std::mem::zeroed() };
    // SAFETY: `ts` is a live, writable timespec for the length of the
    // call; the kernel writes one timespec into it and keeps no pointer.
    let r =
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    if r != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_time_grows_with_work() {
        let (u0, s0) = own_cpu().unwrap();
        let mut x = 0u64;
        for i in 0..20_000_000u64 {
            x = std::hint::black_box(x.wrapping_add(i));
        }
        let (u1, s1) = own_cpu().unwrap();
        assert!(u1 + s1 > u0 + s0);
    }
}
