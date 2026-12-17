//! Chapter 16: `mela limits`, the limits a million lines meet, read from
//! the kernel and printed in the order Chetan meets them: open files (for
//! this process, for one process at most, for the whole machine), the
//! ports a caller's own end is given from, the listen queue, and the
//! memory TCP may use for bytes waiting in sockets. Linux keeps its
//! settings as files under /proc/sys (proc_sys_net(5), proc_sys_fs(5));
//! the Mac answers sysctlbyname(3), through `sys::limits`. Reading needs
//! no administrator on either.

use crate::sys::limits::open_files;
#[cfg(target_os = "linux")]
use crate::sys::limits::page_bytes;
use std::io;

/// One limit: what it limits, the setting's name, and its value as the
/// kernel prints it, with a word on what the value means.
#[derive(Debug, PartialEq)]
pub struct Limit {
    pub what: &'static str,
    pub name: String,
    pub value: String,
}

/// "unlimited" for no limit, the number otherwise.
fn shown(v: Option<u64>) -> String {
    v.map_or("unlimited".to_string(), |n| n.to_string())
}

/// The first `n` numbers in a setting such as "32768\t60999".
pub fn numbers(text: &str) -> Vec<u64> {
    text.split_whitespace()
        .filter_map(|w| w.parse().ok())
        .collect()
}

/// Every limit this machine has, in Chetan's order.
pub fn all() -> io::Result<Vec<Limit>> {
    let (soft, hard) = open_files()?;
    let mut v = vec![Limit {
        what: "open files, this process",
        name: "ulimit -n, ulimit -Hn".into(),
        value: format!("soft {}, hard {}", shown(soft), shown(hard)),
    }];
    v.extend(kernel()?);
    Ok(v)
}

#[cfg(target_os = "linux")]
fn kernel() -> io::Result<Vec<Limit>> {
    let read = |path: &str| -> String {
        std::fs::read_to_string(format!("/proc/sys/{path}"))
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|_| "(not here)".into())
    };
    let name = |path: &str| path.replace('/', ".");
    let mut v = Vec::new();
    let mut one = |what, path: &str, value: String| {
        v.push(Limit {
            what,
            name: name(path),
            value,
        })
    };
    one(
        "open files, one process at most",
        "fs/nr_open",
        read("fs/nr_open"),
    );
    // file-nr: open now, (always 0), the most.
    let nr = numbers(&read("fs/file-nr"));
    one(
        "open files, the whole machine",
        "fs/file-max",
        format!(
            "{}; open now: {}",
            read("fs/file-max"),
            nr.first().copied().unwrap_or(0)
        ),
    );
    let range = read("net/ipv4/ip_local_port_range");
    let ports = match numbers(&range)[..] {
        [lo, hi] if hi >= lo => format!("{range} ({} ports)", hi - lo + 1),
        _ => range,
    };
    one(
        "ports for a caller's own end",
        "net/ipv4/ip_local_port_range",
        ports,
    );
    one(
        "the listen queue",
        "net/core/somaxconn",
        read("net/core/somaxconn"),
    );
    one(
        "half-answered calls waiting",
        "net/ipv4/tcp_max_syn_backlog",
        read("net/ipv4/tcp_max_syn_backlog"),
    );
    let mem = read("net/ipv4/tcp_mem");
    let gib =
        |pages: u64| (pages * page_bytes()) as f64 / (1024.0 * 1024.0 * 1024.0);
    let pages = numbers(&mem);
    let in_gib = pages
        .iter()
        .map(|&p| format!("{:.2}", gib(p)))
        .collect::<Vec<_>>()
        .join(", ");
    one(
        "TCP's buffers, all sockets together",
        "net/ipv4/tcp_mem",
        format!("{mem} pages of {} bytes ({in_gib} GiB)", page_bytes()),
    );
    one(
        "one socket's buffer for bytes in",
        "net/ipv4/tcp_rmem",
        format!("{} bytes", read("net/ipv4/tcp_rmem")),
    );
    one(
        "one socket's buffer for bytes out",
        "net/ipv4/tcp_wmem",
        format!("{} bytes", read("net/ipv4/tcp_wmem")),
    );
    let max = read("net/netfilter/nf_conntrack_max");
    let tracked = read("net/netfilter/nf_conntrack_count");
    one(
        "connections the firewall tracks",
        "net/netfilter/nf_conntrack_max",
        format!("{max}; tracked now: {tracked}"),
    );
    Ok(v)
}

#[cfg(target_os = "macos")]
fn kernel() -> io::Result<Vec<Limit>> {
    use crate::sys::limits::sysctl_number;
    let n = |name: &str| {
        sysctl_number(name)
            .map(|v| v.to_string())
            .unwrap_or_else(|_| "(not here)".into())
    };
    let first = sysctl_number("net.inet.ip.portrange.first")?;
    let last = sysctl_number("net.inet.ip.portrange.last")?;
    Ok(vec![
        Limit {
            what: "open files, one process at most",
            name: "kern.maxfilesperproc".into(),
            value: n("kern.maxfilesperproc"),
        },
        Limit {
            what: "open files, the whole machine",
            name: "kern.maxfiles".into(),
            value: format!(
                "{}; open now: {}",
                n("kern.maxfiles"),
                n("kern.num_files")
            ),
        },
        Limit {
            what: "ports for a caller's own end",
            name: "net.inet.ip.portrange.first, .last".into(),
            value: format!("{first} {last} ({} ports)", last - first + 1),
        },
        Limit {
            what: "the listen queue",
            name: "kern.ipc.somaxconn".into(),
            value: n("kern.ipc.somaxconn"),
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_range_is_two_numbers() {
        assert_eq!(numbers("32768\t60999"), vec![32768, 60999]);
        // Ubuntu's default range holds 60999 - 32768 + 1 = 28232 ports.
        let r = numbers("32768 60999");
        assert_eq!(r[1] - r[0] + 1, 28232);
    }

    #[test]
    fn every_limit_has_a_name_and_a_value() {
        let all = all().unwrap();
        assert!(all.len() >= 5);
        assert!(
            all.iter()
                .all(|l| !l.name.is_empty() && !l.value.is_empty())
        );
        assert_eq!(all[0].what, "open files, this process");
    }
}
