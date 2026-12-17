//! The `mela` command. Chapter 1 gives it three subcommands, chapter 2
//! adds `echo --ask` (one thread asking every phone in turn, with Karan's
//! `--sleep` and the slow-motion `--show`) and `call --times`, and chapter
//! 3 adds `echo --select` (Karan's, with his `--set-bits`), `echo --poll`
//! (with `--wait` and `--show`) and `call --every`. Chapter 4 adds the
//! event loop, `echo --kqueue` on the Mac and `echo --epoll` on Linux (with
//! `--edge`, Karan's, and `--drain`), `--ports` for the server and Chetan's
//! tool, and `call --photo`. Chapter 5 adds `echo --messages` (whole
//! messages, each with its length in front, and a write queue per phone,
//! with `--cap`, `--when-full`, `--always-writable` and `--sndbuf`),
//! `--framed` for the clients, and `mela weak`, Chetan's phone on the weak
//! network. Chapter 6 adds `--idle` (a quiet timer per phone) with
//! `--timers` and `--register` to `echo --messages`, `call --retry`,
//! `mela timers` (Chetan's measurement of the three structures) and `mela
//! clocks` (the time of day against the monotonic clock). Chapter 7 adds the
//! back room to `echo --messages` (`--workers`, Karan's `--thread-per-job`,
//! `--wake`, `--jobs-max`, and `--hash`, a job for a core), `call --ping`
//! and two-message calls, `mela crowd` (phones that talk without a pause),
//! `mela jobs` (Chetan's measurement of the work that blocks) and `mela
//! wake` (the cost of one wake-up). Chapter 8 adds `mela desk`, the desk
//! on mela's loop as a library: no `--kqueue` or `--epoll`, the same
//! command on both kernels, with callbacks or, with `--async`, a task per
//! phone. Chapter 9 adds `mela http`, the HTTP/1.1 server (port 2380), with
//! `--root`, `--idle` and `--header-time`; `mela load --http PATH`, Chetan's
//! phones asking for a page again and again on one line each; and `mela
//! drip`, phones that send a request one byte at a time. Chapter 10 adds
//! `mela broker`, publish and subscribe in Redis's protocol (port 2379),
//! with the limits for a subscriber that does not read (`--hard`, `--soft`,
//! `--soft-for`, sizes as redis.conf writes them: 32mb is 32 × 1024 × 1024
//! bytes) and `--copy`; `mela fanout`, Chetan's subscribers, who time one
//! announcement (`--readers` threads, `--from-ips` 127.1.0.x addresses on
//! Linux); and `mela slow`, the phone that never reads:
//!
//!   mela echo [--port 2300] [--threads | --ask [--sleep MS] [--show]
//!             | --select [--set-bits N] | --poll [--wait MS] [--show]
//!             | --kqueue | --epoll [--edge [--drain]] [--wait MS] [--show]
//!               [--ports N]
//!             | --kqueue | --epoll --messages [--cap BYTES
//!               [--when-full pause|drop]] [--always-writable]
//!               [--sndbuf BYTES] [--show] [--ports N]
//!               [--idle SECONDS [--timers list|heap|wheel]]
//!               [--register FILE] [--hash] [--workers N | --thread-per-job
//!               [--wake pipe|eventfd|user] [--jobs-max N]]]
//!   mela call [--port 2300] [--hold SECONDS] [--times N [--every MS]]
//!             [--photo | --framed [--retry MS [--tries N]] [--ping]
//!             [--photo [--hang-up]]] [TEXT]
//!   mela load [--port 2300] [--ports N] [--phones N] [--hold SECONDS]
//!             [--framed] (Chetan's tool)
//!   mela weak [--port 2300] [--piece BYTES] [--gap MS] [--read BYTES]
//!             [--read-gap MS] [--for SECONDS]
//!   mela timers [--timers list|heap|wheel] [--held N] [--ops N]
//!   mela clocks [--for SECONDS]
//!   mela crowd [--port 2300] [--phones N] [--for SECONDS] [--ping]
//!   mela jobs --job fsync|read|lookup|hash [--workers N | --thread-per-job]
//!             [--jobs N] [--file FILE] [--wake pipe|eventfd|user]
//!   mela wake [--wake pipe|eventfd|user] [--times N]
//!   mela desk [--port 2300] [--ports N] [--async] [--register FILE
//!             [--no-sync]] [--workers N] [--show]
//!   mela http [--port 2380] [--ports N] [--root DIR] [--idle SECONDS]
//!             [--header-time SECONDS] [--workers N] [--sndbuf BYTES]
//!             [--show]
//!   mela load --http PATH [--port 2380] [--phones N] [--for SECONDS]
//!   mela drip [--port 2380] [--phones N] [--every MS] [--for SECONDS]
//!   mela broker [--port 2379] [--ports N] [--hard SIZE] [--soft SIZE]
//!             [--soft-for SECONDS] [--copy] [--sndbuf BYTES] [--show]
//!   mela fanout [--port 2379] [--phones N] [--readers N] [--times N]
//!             [--from-ips N] [TEXT]
//!   mela slow [--port 2379] [--photos N] [--every MS] [--for SECONDS]
//!             [--rcvbuf BYTES]
//!
//! Chapter 11 adds `mela db`, `mela powercut` and `mela load --db`, and
//! chapter 12 `mela load --echo`, Chetan's phones for any echo server,
//! mela's or another runtime's (USAGE has their options).
//!
//! Chapter 15 adds `mela desk --loops N` (one loop on each of N cores, with
//! `--accept shared|exclusive|reuseport|hand`, `--work`, extra work for
//! each message, and `--short-reads`, no read to hear "not now" after a
//! short one), `mela db --shards N` (with `--shard-port P`, where shard k
//! also listens alone on P + k) and `mela db --locked N` (Karan's), and to
//! Chetan's tools `load --db --shard-aware` and `load --echo --mixed`.
//!
//! Chapter 16 adds `mela limits` (the limits a million lines meet, read
//! from the kernel), `echo --epoll --backlog N` (a longer listen queue
//! than Rust's 128), `load --db --from-ips N`, the server's CPU while the
//! phones are quiet and the tool's own memory in `load --echo`, `load
//! --db --warm SECONDS` (a window that leaves out the first seconds), and the
//! time each lakh of subscribers had the photo in `mela fanout`.
//!
//! Every server listens on 127.0.0.1 only, so nothing outside this
//! machine can reach it.

use mela::buffer::frame;
use mela::desk;
use mela::echo;
use mela::event_loop;
use mela::messages::{self, WhenFull};
use mela::nonblocking::{self, Options};
use mela::poller::{KERNEL, Trigger};
use mela::pool::{self, Workers};
use mela::readiness;
use mela::sys::memory::resident_kib;
use mela::timer::{self, Kind};
use mela::waker::{self, How};
use std::net::{SocketAddr, TcpListener};
use std::os::fd::AsRawFd;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str =
    "usage: mela echo [--port P] [--threads | --ask [--sleep MS] [--show]
                 | --select [--set-bits N] | --poll [--wait MS] [--show]
                 | --kqueue | --epoll [--edge [--drain]] [--wait MS] [--show]
                   [--ports N] [--backlog N]
                 | --kqueue | --epoll --messages [--cap BYTES
                   [--when-full pause|drop]] [--always-writable]
                   [--sndbuf BYTES] [--show] [--ports N]
                   [--idle SECONDS [--timers list|heap|wheel]]
                   [--register FILE] [--hash] [--workers N | --thread-per-job
                   [--wake pipe|eventfd|user] [--jobs-max N]]]
       mela call [--port P] [--hold SECONDS] [--times N [--every MS]]
                 [--photo | --framed [--retry MS [--tries N]] [--ping]
                 [--photo [--hang-up]]] [TEXT]
       mela load [--port P] [--ports N] [--phones N] [--hold SECONDS]
                 [--framed]
       mela weak [--port P] [--piece BYTES] [--gap MS] [--read BYTES]
                 [--read-gap MS] [--for SECONDS]
       mela timers [--timers list|heap|wheel] [--held N] [--ops N]
       mela clocks [--for SECONDS]
       mela crowd [--port P] [--phones N] [--for SECONDS] [--ping]
       mela jobs --job fsync|read|lookup|hash [--workers N | --thread-per-job]
                 [--jobs N] [--file FILE] [--wake pipe|eventfd|user]
       mela wake [--wake pipe|eventfd|user] [--times N]
       mela desk [--port P] [--ports N] [--async] [--register FILE
                 [--no-sync]] [--workers N] [--show]
       mela desk --loops N [--accept shared|exclusive|reuseport|hand]
                 [--work ROUNDS] [--short-reads] [--port P] [--ports N]
                 [--workers N]
       mela http [--port P] [--ports N] [--root DIR] [--idle SECONDS]
                 [--header-time SECONDS] [--workers N] [--sndbuf BYTES]
                 [--show]
       mela load --http PATH [--port P] [--phones N] [--for SECONDS]
       mela drip [--port P] [--phones N] [--every MS] [--for SECONDS]
       mela broker [--port P] [--ports N] [--hard SIZE] [--soft SIZE]
                 [--soft-for SECONDS] [--copy] [--sndbuf BYTES] [--show]
       mela fanout [--port P] [--phones N] [--readers N] [--times N]
                 [--from-ips N] [TEXT]
       mela slow [--port P] [--photos N] [--every MS] [--for SECONDS]
                 [--rcvbuf BYTES]
       mela db [--port P] [--ports N] [--dir DIR] [--commit each|group
               |periodic [--every MS]] [--memtable-kib N] [--compact-at N]
               [--workers N] [--sync full|plain] [--witness] [--show]
               [--shards N [--shard-port P] | --locked N]
               [--accept shared|exclusive|reuseport|hand]
       mela powercut --dir DIR
       mela load --db [--port P] [--ports N] [--phones N] [--for SECONDS]
                 [--every MS | --busy N] [--reads PERCENT] [--first-id N]
                 [--acked FILE] [--check FILE] [--pace N]
                 [--threads N] [--shard-aware] [--from-ips N]
                 [--warm SECONDS]
       mela load --echo [--port P] [--ports N] [--phones N] [--from-ips N]
                 [--pace N] [--quiet SECONDS] [--every MS] [--busy N]
                 [--for SECONDS] [--threads N] [--watch PID] [--mixed]
       mela limits
       mela --version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mela: error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// The options every subcommand shares, read from the command line.
struct Opts {
    port: u16,
    threads: bool,
    ask: bool,
    select: bool,
    poll: bool,
    kqueue: bool,
    epoll: bool,
    edge: bool,
    drain: bool,
    photo: bool,
    messages: bool,
    framed: bool,
    always_writable: bool,
    cap: Option<usize>,
    when_full: Option<String>,
    sndbuf: Option<usize>,
    piece: usize,
    gap_ms: u64,
    read: usize,
    read_gap_ms: u64,
    for_secs: Option<u64>,
    ports: u16,
    set_bits: Option<usize>,
    wait_ms: Option<i32>,
    every_ms: Option<u64>,
    sleep_ms: u64,
    show: bool,
    times: usize,
    hold: u64,
    phones: usize,
    text: Option<String>,
    idle: Option<f64>,
    timers: Option<String>,
    register: Option<String>,
    retry_ms: Option<u64>,
    tries: u32,
    held: usize,
    ops: usize,
    phones_set: bool,
    hash: bool,
    workers: Option<usize>,
    thread_per_job: bool,
    wake: Option<String>,
    jobs_max: Option<usize>,
    ping: bool,
    hang_up: bool,
    job: Option<String>,
    jobs: Option<usize>,
    file: Option<String>,
    tasks: bool,
    no_sync: bool,
    port_set: bool,
    root: Option<String>,
    header_time: Option<f64>,
    http: Option<String>,
    hard: Option<usize>,
    soft: Option<usize>,
    soft_for: Option<f64>,
    copy: bool,
    readers: Option<usize>,
    from_ips: usize,
    photos: Option<usize>,
    rcvbuf: Option<usize>,
    loops: Option<usize>,
    accept: Option<String>,
    work: u32,
    short_reads: bool,
    backlog: Option<i32>,
}

fn parse(args: &[String]) -> Result<Opts, String> {
    let mut o = Opts {
        port: 2300,
        threads: false,
        ask: false,
        select: false,
        poll: false,
        kqueue: false,
        epoll: false,
        edge: false,
        drain: false,
        photo: false,
        messages: false,
        framed: false,
        always_writable: false,
        cap: None,
        when_full: None,
        sndbuf: None,
        piece: 10_000,
        gap_ms: 50,
        read: 4096,
        read_gap_ms: 0,
        for_secs: None,
        ports: 1,
        set_bits: None,
        wait_ms: None,
        every_ms: None,
        sleep_ms: 0,
        show: false,
        times: 0,
        hold: 0,
        phones: 1000,
        text: None,
        idle: None,
        timers: None,
        register: None,
        retry_ms: None,
        tries: 4,
        held: 10_000,
        ops: 10_000,
        phones_set: false,
        hash: false,
        workers: None,
        thread_per_job: false,
        wake: None,
        jobs_max: None,
        ping: false,
        hang_up: false,
        job: None,
        jobs: None,
        file: None,
        tasks: false,
        no_sync: false,
        port_set: false,
        root: None,
        header_time: None,
        http: None,
        hard: None,
        soft: None,
        soft_for: None,
        copy: false,
        readers: None,
        from_ips: 0,
        photos: None,
        rcvbuf: None,
        loops: None,
        accept: None,
        work: 0,
        short_reads: false,
        backlog: None,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next().ok_or(format!("{name} needs a value")).cloned()
        };
        match a.as_str() {
            "--port" => {
                o.port = num(&value("--port")?)?;
                o.port_set = true;
            }
            "--root" => o.root = Some(value("--root")?),
            "--header-time" => {
                o.header_time = Some(num(&value("--header-time")?)?)
            }
            "--http" => o.http = Some(value("--http")?),
            "--hard" => o.hard = Some(size(&value("--hard")?)?),
            "--soft" => o.soft = Some(size(&value("--soft")?)?),
            "--soft-for" => o.soft_for = Some(num(&value("--soft-for")?)?),
            "--copy" => o.copy = true,
            "--readers" => o.readers = Some(num(&value("--readers")?)?),
            "--from-ips" => o.from_ips = num(&value("--from-ips")?)?,
            "--photos" => o.photos = Some(num(&value("--photos")?)?),
            "--rcvbuf" => o.rcvbuf = Some(num(&value("--rcvbuf")?)?),
            "--loops" => o.loops = Some(num(&value("--loops")?)?),
            "--accept" => o.accept = Some(value("--accept")?),
            "--work" => o.work = num(&value("--work")?)?,
            "--short-reads" => o.short_reads = true,
            "--backlog" => o.backlog = Some(num(&value("--backlog")?)?),
            "--hold" => o.hold = num(&value("--hold")?)?,
            "--phones" => {
                o.phones = num(&value("--phones")?)?;
                o.phones_set = true;
            }
            "--ports" => o.ports = num(&value("--ports")?)?,
            "--sleep" => o.sleep_ms = num(&value("--sleep")?)?,
            "--times" => o.times = num(&value("--times")?)?,
            "--set-bits" => o.set_bits = Some(num(&value("--set-bits")?)?),
            "--wait" => o.wait_ms = Some(num(&value("--wait")?)?),
            "--every" => o.every_ms = Some(num(&value("--every")?)?),
            "--cap" => o.cap = Some(num(&value("--cap")?)?),
            "--when-full" => o.when_full = Some(value("--when-full")?),
            "--sndbuf" => o.sndbuf = Some(num(&value("--sndbuf")?)?),
            "--piece" => o.piece = num(&value("--piece")?)?,
            "--gap" => o.gap_ms = num(&value("--gap")?)?,
            "--read" => o.read = num(&value("--read")?)?,
            "--read-gap" => o.read_gap_ms = num(&value("--read-gap")?)?,
            "--for" => o.for_secs = Some(num(&value("--for")?)?),
            "--idle" => o.idle = Some(num(&value("--idle")?)?),
            "--timers" => o.timers = Some(value("--timers")?),
            "--register" => o.register = Some(value("--register")?),
            "--retry" => o.retry_ms = Some(num(&value("--retry")?)?),
            "--tries" => o.tries = num(&value("--tries")?)?,
            "--held" => o.held = num(&value("--held")?)?,
            "--ops" => o.ops = num(&value("--ops")?)?,
            "--workers" => o.workers = Some(num(&value("--workers")?)?),
            "--wake" => o.wake = Some(value("--wake")?),
            "--jobs-max" => o.jobs_max = Some(num(&value("--jobs-max")?)?),
            "--job" => o.job = Some(value("--job")?),
            "--jobs" => o.jobs = Some(num(&value("--jobs")?)?),
            "--file" => o.file = Some(value("--file")?),
            "--hash" => o.hash = true,
            "--async" => o.tasks = true,
            "--no-sync" => o.no_sync = true,
            "--thread-per-job" => o.thread_per_job = true,
            "--ping" => o.ping = true,
            "--hang-up" => o.hang_up = true,
            "--messages" => o.messages = true,
            "--framed" => o.framed = true,
            "--always-writable" => o.always_writable = true,
            "--select" => o.select = true,
            "--poll" => o.poll = true,
            "--kqueue" => o.kqueue = true,
            "--epoll" => o.epoll = true,
            "--edge" => o.edge = true,
            "--drain" => o.drain = true,
            "--photo" => o.photo = true,
            "--threads" => o.threads = true,
            "--ask" => o.ask = true,
            "--show" => o.show = true,
            s if s.starts_with("--") => return Err(format!("unknown {s}")),
            s => o.text = Some(s.to_string()),
        }
    }
    Ok(o)
}

fn num<T: std::str::FromStr>(s: &str) -> Result<T, String> {
    s.parse().map_err(|_| format!("not a number: {s}"))
}

/// Chapter 10: a size as redis.conf writes one: bytes, or a number and
/// kb, mb or gb (1024, 1024 × 1024, 1024 × 1024 × 1024 bytes).
fn size(s: &str) -> Result<usize, String> {
    let low = s.to_ascii_lowercase();
    let (digits, unit) = match low.len().checked_sub(2) {
        Some(i) if low.is_char_boundary(i) && low[i..].ends_with('b') => {
            match &low[i..] {
                "kb" => (&low[..i], 1usize << 10),
                "mb" => (&low[..i], 1 << 20),
                "gb" => (&low[..i], 1 << 30),
                _ => (&low[..], 1),
            }
        }
        _ => (&low[..], 1),
    };
    let n: usize = num(digits)?;
    n.checked_mul(unit).ok_or(format!("too big: {s}"))
}

fn run(args: &[String]) -> Result<(), String> {
    let (cmd, rest) = args.split_first().ok_or(USAGE)?;
    if cmd == "--version" {
        println!("mela {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // Chapter 11: the database and its tools read their own options.
    match cmd.as_str() {
        "limits" if rest.is_empty() => return limits(),
        "limits" => return Err("usage: mela limits".into()),
        "db" => return db(rest),
        "powercut" => return powercut(rest),
        "load" if rest.iter().any(|a| a == "--db") => return db_load(rest),
        "load" if rest.iter().any(|a| a == "--echo") => {
            return echo_load(rest);
        }
        _ => {}
    }
    let mut o = parse(rest)?;
    // Chapter 9: the HTTP server and its phones use port 2380 (env.sh).
    let web = cmd == "http" || cmd == "drip" || o.http.is_some();
    if web && !o.port_set {
        o.port = 2380;
    }
    // Chapter 10: the broker and its phones use port 2379 (env.sh).
    if matches!(cmd.as_str(), "broker" | "fanout" | "slow") && !o.port_set {
        o.port = 2379;
    }
    let at = SocketAddr::from(([127, 0, 0, 1], o.port));
    match cmd.as_str() {
        "echo" => serve(at, &o),
        "call" => call(at, &o),
        "load" if o.http.is_some() => hammer(at, &o),
        "load" => load(at, &o),
        "weak" => weak(at, &o),
        "timers" => timers(&o),
        "clocks" => clocks(&o),
        "crowd" => crowd(at, &o),
        "jobs" => jobs(&o),
        "wake" => wake(&o),
        "desk" => desk(at, &o),
        "http" => http(at, &o),
        "drip" => drip(at, &o),
        "broker" => broker(at, &o),
        "fanout" => fanout(at, &o),
        "slow" => slow(at, &o),
        _ => Err(USAGE.into()),
    }
}

/// Chapter 16: `mela limits`, what a million lines meet on this machine.
fn limits() -> Result<(), String> {
    let kernel = if cfg!(target_os = "linux") {
        std::fs::read_to_string("/proc/sys/kernel/osrelease")
            .map(|r| format!("Linux {}", r.trim()))
            .unwrap_or_else(|_| "Linux".into())
    } else {
        "macOS".to_string()
    };
    println!("mela limits: what a million lines meet, read from {kernel}");
    for l in mela::limits::all().map_err(|e| e.to_string())? {
        println!("{} ({}): {}", l.what, l.name, l.value);
    }
    Ok(())
}

/// `mela echo`: about the smallest server there is.
fn serve(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let modes = [o.threads, o.ask, o.select, o.poll, o.kqueue, o.epoll];
    if modes.iter().filter(|m| **m).count() > 1 {
        return Err(
            "one of --threads, --ask, --select, --poll, --kqueue, --epoll"
                .into(),
        );
    }
    let lit = o.kqueue || o.epoll;
    if lit && !(o.kqueue && KERNEL == "kqueue" || o.epoll && KERNEL == "epoll")
    {
        return Err(format!("this machine has {KERNEL}: --{KERNEL}"));
    }
    if o.sleep_ms > 0 && !o.ask {
        return Err("--sleep goes with --ask".into());
    }
    if o.show && !(o.ask || o.poll || lit) {
        return Err(
            "--show goes with --ask, --poll, --kqueue or --epoll".into()
        );
    }
    if o.set_bits.is_some() && !o.select {
        return Err("--set-bits goes with --select".into());
    }
    if o.wait_ms.is_some() && !(o.poll || lit) {
        return Err("--wait goes with --poll, --kqueue or --epoll".into());
    }
    if o.edge && !lit || o.drain && !o.edge {
        return Err(
            "--edge goes with --kqueue or --epoll, --drain with --edge".into(),
        );
    }
    if o.ports != 1 && !lit || o.ports == 0 {
        return Err("--ports goes with --kqueue or --epoll, from 1".into());
    }
    if o.backlog.is_some() && !lit || o.backlog.is_some_and(|n| n < 1) {
        return Err("--backlog goes with --kqueue or --epoll, from 1".into());
    }
    let for_messages = o.cap.is_some()
        || o.when_full.is_some()
        || o.always_writable
        || o.sndbuf.is_some()
        || o.idle.is_some()
        || o.register.is_some()
        || o.hash
        || o.workers.is_some()
        || o.thread_per_job;
    if o.messages && !lit || for_messages && !o.messages {
        return Err("--messages goes with --kqueue or --epoll; --cap, \
                    --when-full, --always-writable, --sndbuf, --idle, \
                    --register, --hash, --workers and --thread-per-job with \
                    --messages"
            .into());
    }
    if o.workers.is_some() && o.thread_per_job || o.workers == Some(0) {
        return Err("one of --workers N (from 1) and --thread-per-job".into());
    }
    let back_room = o.workers.is_some() || o.thread_per_job;
    if (o.wake.is_some() || o.jobs_max.is_some()) && !back_room {
        return Err("--wake and --jobs-max go with --workers or \
                    --thread-per-job"
            .into());
    }
    if o.timers.is_some() && o.idle.is_none() {
        return Err("--timers goes with --idle".into());
    }
    if o.messages && (o.edge || o.wait_ms.is_some()) {
        return Err("--messages is level-triggered and waits as long as \
                    it takes: no --edge, no --wait"
            .into());
    }
    if o.when_full.is_some() && o.cap.is_none() {
        return Err("--when-full goes with --cap".into());
    }
    if lit {
        return serve_lit_lines(at, o);
    }
    let listener = TcpListener::bind(at).map_err(|e| format!("{at}: {e}"))?;
    let defaults = readiness::Options::default();
    let ropts = readiness::Options {
        wait_ms: o.wait_ms.unwrap_or(defaults.wait_ms),
        show: o.show,
        set_bits: o.set_bits.unwrap_or(defaults.set_bits),
    };
    let how = if o.threads {
        "a thread per phone".to_string()
    } else if o.ask {
        format!(
            "one thread asking every phone in turn, sleep {} ms",
            o.sleep_ms
        )
    } else if o.select {
        format!(
            "file descriptor {}, select, a set of {} bits",
            listener.as_raw_fd(),
            ropts.set_bits
        )
    } else if o.poll {
        let wait = match ropts.wait_ms {
            -1 => "as long as it takes".to_string(),
            ms => format!("at most {ms} ms"),
        };
        format!(
            "file descriptor {}, poll, waiting {wait}",
            listener.as_raw_fd()
        )
    } else {
        "one phone at a time".to_string()
    };
    echo::say(&format!("listening on {at}, {how}"));
    let done = if o.threads {
        echo::serve_thread_per_phone(listener)
    } else if o.ask {
        let opts = Options {
            sleep: Duration::from_millis(o.sleep_ms),
            show: o.show,
        };
        nonblocking::serve_by_asking(listener, opts)
    } else if o.select {
        readiness::serve_by_select(listener, ropts)
    } else if o.poll {
        readiness::serve_by_poll(listener, ropts)
    } else {
        echo::serve_one_at_a_time(listener)
    };
    done.map_err(|e| e.to_string())
}

/// `mela echo --kqueue` or `--epoll`: the event loop, on `--ports` ports
/// from `--port` up.
fn serve_lit_lines(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let mut listeners = Vec::new();
    for k in 0..o.ports {
        let port = at.port().checked_add(k).ok_or("--ports: past 65535")?;
        let a = SocketAddr::new(at.ip(), port);
        let l = TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?;
        // Chapter 16: a longer listen queue than Rust's 128, if asked; the
        // kernel gives at most its own limit (somaxconn).
        if let Some(n) = o.backlog {
            mela::sys::connect::waiting_room(&l, n)
                .map_err(|e| format!("{a}: listen: {e}"))?;
        }
        listeners.push(l);
    }
    if o.messages {
        return serve_messages(at, o, listeners);
    }
    let opts = event_loop::Options {
        trigger: if o.edge {
            Trigger::Edge
        } else {
            Trigger::Level
        },
        drain: o.drain,
        wait_ms: o.wait_ms.unwrap_or(-1),
        show: o.show,
    };
    let fds: Vec<String> = listeners
        .iter()
        .map(|l| l.as_raw_fd().to_string())
        .collect();
    let wait = match opts.wait_ms {
        -1 => "as long as it takes".to_string(),
        ms => format!("at most {ms} ms"),
    };
    let how = match (o.edge, o.drain) {
        (false, _) => "level-triggered, one read a wake-up",
        (true, false) => "edge-triggered, one read a wake-up",
        (true, true) => "edge-triggered, reading until not now",
    };
    let ports = if o.ports == 1 {
        String::new()
    } else {
        format!(" to {}", at.port() + o.ports - 1)
    };
    let queue = match o.backlog {
        Some(n) => format!("; a listen queue of {n} asked for"),
        None => String::new(),
    };
    echo::say(&format!(
        "listening on {at}{ports}, file descriptor {}, {KERNEL}, {how}, \
         waiting {wait}{queue}",
        fds.join(" and ")
    ));
    event_loop::serve_lit_lines(listeners, opts).map_err(|e| e.to_string())
}

/// `mela echo --kqueue --messages` (or `--epoll`): whole messages, an
/// input buffer and a write queue per phone.
fn serve_messages(
    at: SocketAddr,
    o: &Opts,
    listeners: Vec<TcpListener>,
) -> Result<(), String> {
    let when_full = match o.when_full.as_deref() {
        None | Some("pause") => WhenFull::Pause,
        Some("drop") => WhenFull::Drop,
        Some(w) => return Err(format!("--when-full {w}: pause or drop")),
    };
    let kind = match o.timers.as_deref() {
        None => Kind::Wheel,
        Some(k) => Kind::parse(k).ok_or("--timers: list, heap or wheel")?,
    };
    let idle = match o.idle {
        Some(s) if s > 0.0 => Some((s * 1000.0).round() as u64),
        Some(_) => return Err("--idle: more than 0 seconds".into()),
        None => None,
    };
    let back_room = back_room(o);
    let wake = wake_how(o)?;
    let opts = messages::Options {
        cap: o.cap,
        when_full,
        always_writable: o.always_writable,
        sndbuf: o.sndbuf,
        show: o.show,
        idle,
        timers: kind,
        register: o.register.as_ref().map(Into::into),
        hash: o.hash,
        back_room,
        wake,
        jobs_max: o.jobs_max,
    };
    let fds: Vec<String> = listeners
        .iter()
        .map(|l| l.as_raw_fd().to_string())
        .collect();
    let ports = if o.ports == 1 {
        String::new()
    } else {
        format!(" to {}", at.port() + o.ports - 1)
    };
    let queue = match (o.cap, when_full) {
        (None, _) => "a write queue that grows without limit".to_string(),
        (Some(c), WhenFull::Pause) => {
            format!("a write queue of at most {c} bytes, then stop reading")
        }
        (Some(c), WhenFull::Drop) => {
            format!("a write queue of at most {c} bytes, then hang up")
        }
    };
    let ask = if o.always_writable {
        "always"
    } else {
        "only while the queue is not empty"
    };
    let quiet = match idle {
        Some(ms) => format!(
            "; a phone with nothing moving for {ms} ms is hung up on \
             (timers: {})",
            kind.name()
        ),
        None => String::new(),
    };
    let register = match &o.register {
        Some(_) => "; every message written to the register on disk first",
        None => "",
    };
    let hash = if o.hash {
        format!("; every message hashed {} times first", pool::HASH_ROUNDS)
    } else {
        String::new()
    };
    let who = match back_room {
        None if o.register.is_some() || o.hash => "; by the loop itself".into(),
        None => String::new(),
        Some(Workers::Fixed(n)) => format!(
            "; in the back room: {n} worker{}, waking the loop with {}{}",
            if n == 1 { "" } else { "s" },
            wake.name(),
            jobs_max_said(o)
        ),
        Some(Workers::PerJob) => format!(
            "; in the back room: a thread per job, waking the loop with {}",
            wake.name()
        ),
    };
    echo::say(&format!(
        "listening on {at}{ports}, file descriptor {}, {KERNEL}, whole \
         messages with a 4-byte length; {queue}; asking for room to write \
         {ask}{quiet}{register}{hash}{who}",
        fds.join(" and ")
    ));
    messages::serve_messages(listeners, opts).map_err(|e| e.to_string())
}

/// `mela desk`: the desk on mela's loop as a library, on `--ports` ports
/// from `--port` up. One command for both kernels.
fn desk(at: SocketAddr, o: &Opts) -> Result<(), String> {
    echo::set_name("desk");
    if o.no_sync && o.register.is_none() {
        return Err("--no-sync goes with --register".into());
    }
    if o.ports == 0 || o.workers == Some(0) {
        return Err("--ports and --workers from 1".into());
    }
    let mut listeners = Vec::new();
    for k in 0..o.ports {
        let port = at.port().checked_add(k).ok_or("--ports: past 65535")?;
        let a = SocketAddr::new(at.ip(), port);
        listeners.push(TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?);
    }
    let opts = desk::Options {
        register: o.register.as_ref().map(Into::into),
        sync: !o.no_sync,
        workers: o.workers.unwrap_or(4),
        show: o.show,
        work: o.work,
        short_reads: o.short_reads,
    };
    if let Some(loops) = o.loops {
        return desk_on_loops(at, o, loops, listeners, opts);
    }
    let ports = if o.ports == 1 {
        String::new()
    } else {
        format!(" to {}", at.port() + o.ports - 1)
    };
    let job = match (&opts.register, opts.sync) {
        (None, _) => "the receipt sent at once".to_string(),
        (Some(_), s) => format!(
            "every message written to the register{} in the back room \
             ({} workers), then the receipt",
            if s { " and synced" } else { ", not synced," },
            opts.workers
        ),
    };
    let style = if o.tasks {
        "async/await: a task per phone".to_string()
    } else {
        format!(
            "callbacks: {} bytes of state per phone",
            desk::phone_bytes()
        )
    };
    echo::say(&format!(
        "desk on {at}{ports}, {KERNEL} underneath; {style}; {job}"
    ));
    let done = if o.tasks {
        desk::serve_with_tasks(listeners, opts)
    } else {
        desk::serve_with_callbacks(listeners, opts)
    };
    done.map_err(|e| e.to_string())
}

/// Chapter 15: `mela desk --loops N [--accept shared|exclusive|reuseport
/// |hand] [--work ROUNDS]`: a desk on each of N loops, one thread each.
fn desk_on_loops(
    at: SocketAddr,
    o: &Opts,
    loops: usize,
    listeners: Vec<TcpListener>,
    opts: desk::Options,
) -> Result<(), String> {
    use mela::cores::{Accept, Plan};
    if loops == 0 || o.tasks || opts.register.is_some() {
        return Err("--loops from 1, with callbacks and no register".into());
    }
    let accept = match &o.accept {
        Some(a) => Accept::parse(a)
            .ok_or("--accept shared, exclusive, reuseport or hand")?,
        None => Accept::best(),
    };
    // The loops open their own listeners.
    let ports: Vec<_> = listeners
        .iter()
        .filter_map(|l| match l.local_addr() {
            Ok(SocketAddr::V4(a)) => Some(a),
            _ => None,
        })
        .collect();
    drop(listeners);
    let work = if opts.work == 0 {
        "the receipt sent at once".to_string()
    } else {
        format!(
            "each message's fingerprint worked out {} times in the loop, \
             then the receipt",
            opts.work
        )
    };
    echo::say(&format!(
        "desk on {at}, {} port(s), {loops} loops, one thread each, {KERNEL} \
         underneath; accept: {}; {work}",
        ports.len(),
        accept.name()
    ));
    let plan = Plan {
        loops,
        accept,
        ports,
        workers: opts.workers,
        report: true,
    };
    desk::serve_on_loops(plan, opts).map_err(|e| e.to_string())
}

/// `mela weak`: Chetan's phone on the weak network: it sends in pieces and
/// reads slowly. Once in slow motion, or `--for` seconds of photos.
fn weak(at: SocketAddr, o: &Opts) -> Result<(), String> {
    if o.piece == 0 || o.read == 0 {
        return Err("--piece and --read need at least 1 byte".into());
    }
    let w = messages::Weak {
        piece: o.piece,
        gap_ms: o.gap_ms,
        read: o.read,
        read_gap_ms: o.read_gap_ms,
    };
    match o.for_secs {
        None => {
            let got =
                messages::weak_once(at, w).map_err(|e| format!("{at}: {e}"))?;
            if got == 92 + 30_724 {
                Ok(())
            } else {
                Err(format!("{got} of {} bytes came back", 92 + 30_724))
            }
        }
        Some(secs) => {
            messages::weak_for(at, w, secs)
                .map_err(|e| format!("{at}: {e}"))?;
            Ok(())
        }
    }
}

/// `mela call`: one phone, with the time of every step.
fn call(at: SocketAddr, o: &Opts) -> Result<(), String> {
    // Chapter 7: two messages in one write, or a phone that hangs up.
    if o.photo && o.framed {
        return if o.hang_up {
            messages::photo_and_hang_up(at)
        } else {
            messages::photo_then_line(at)
        }
        .map_err(|e| format!("{at}: {e}"));
    }
    if o.hang_up {
        return Err("--hang-up goes with --framed --photo".into());
    }
    if o.photo {
        let patience = Duration::from_secs(10);
        let (phone, back) =
            echo::call_photo(at, patience).map_err(|e| format!("{at}: {e}"))?;
        let me = phone.local_addr().map_err(|e| e.to_string())?;
        if o.hold > 0 {
            println!("phone {me}: holding the line for {} s", o.hold);
            thread::sleep(Duration::from_secs(o.hold));
        }
        drop(phone);
        println!("phone {me}: hung up");
        return if back == echo::PHOTO {
            Ok(())
        } else {
            Err(format!("{back} of {} bytes came back", echo::PHOTO))
        };
    }
    let text = match &o.text {
        Some(t) => format!("{t}\n"),
        None => echo::GUDIYA.to_string(),
    };
    // Chapter 6: the desk's announcement with a retry timer.
    if let Some(ms) = o.retry_ms {
        if !o.framed || o.times > 0 || o.tries == 0 {
            return Err("--retry goes with --framed, without --times, and \
                        --tries from 1"
                .into());
        }
        messages::call_with_retry(at, text.as_bytes(), ms, o.tries, 500)
            .map_err(|e| format!("{at}: {e}"))?;
        return Ok(());
    }
    // Chapter 5: the same line, with its length in front. Chapter 7: a
    // ping is a message with nothing in it, its length 0.
    if o.ping && !o.framed {
        return Err("--ping goes with --framed".into());
    }
    let text = if o.ping {
        frame(b"")
    } else if o.framed {
        frame(text.as_bytes())
    } else {
        text.into_bytes()
    };
    let start = Instant::now();
    let patience = Duration::from_secs(600);
    let mut phone =
        echo::call(at, &text, patience).map_err(|e| format!("{at}: {e}"))?;
    let me = phone.local_addr().map_err(|e| e.to_string())?;
    if o.times > 0 {
        let mut took = match o.every_ms {
            Some(ms) => echo::call_every(
                &mut phone,
                &text,
                o.times,
                Duration::from_millis(ms),
            ),
            None => echo::call_again(&mut phone, &text, o.times),
        }
        .map_err(|e| format!("{at}: {e}"))?;
        took.sort();
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1000.0;
        println!(
            "phone {me}: {} more lines, each back in: median {:.3} ms, \
             lowest {:.3} ms, highest {:.3} ms",
            o.times,
            (ms(took[(took.len() - 1) / 2]) + ms(took[took.len() / 2])) / 2.0,
            ms(took[0]),
            ms(took[took.len() - 1])
        );
    }
    if o.hold > 0 {
        println!("phone {me}: holding the line for {} s", o.hold);
        thread::sleep(Duration::from_secs(o.hold));
    }
    drop(phone);
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("phone {me}: hung up at {ms:.1} ms");
    Ok(())
}

/// `mela load`: Chetan's tool. Many phones, one after another, then the
/// count; the lines stay open for `--hold` seconds.
fn load(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let to: Vec<SocketAddr> = (0..o.ports.max(1))
        .map(|k| SocketAddr::new(at.ip(), at.port() + k))
        .collect();
    let line = if o.framed {
        frame(echo::GUDIYA.as_bytes())
    } else {
        echo::GUDIYA.as_bytes().to_vec()
    };
    let start = Instant::now();
    let (count, held) = echo::load_across(&to, o.phones, &line);
    let secs = start.elapsed().as_secs_f64();
    println!(
        "Chetan's count: {} phones connected, {} replied, {} refused, \
         in {secs:.3} s",
        count.connected, count.replied, count.refused
    );
    if let Some(e) = &count.first_error {
        println!("Chetan's count: first error: {e}");
    }
    println!(
        "Gudiya's announcement: {n} bytes out and the same {n} back, \
         on {} of {} phones",
        count.replied,
        o.phones,
        n = line.len()
    );
    println!(
        "Chetan's count: holding {} lines for {} s",
        held.len(),
        o.hold
    );
    thread::sleep(Duration::from_secs(o.hold));
    // Chapter 6: how many of the lines the server hung up on meanwhile (a
    // read of 0, or a reset, at once; "not now" means still on the line).
    let mut gone = 0;
    for mut phone in held {
        use std::io::Read;
        let _ = phone.set_nonblocking(true);
        let mut b = [0u8; 1];
        match phone.read(&mut b) {
            Ok(0) => gone += 1,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
            Err(_) => gone += 1,
            Ok(_) => {}
        }
    }
    println!(
        "Chetan's count: after {} s, the server had hung up on {gone} of \
         {} lines",
        o.hold, count.connected
    );
    if count.replied == o.phones {
        Ok(())
    } else {
        Err(format!("{} of {} phones replied", count.replied, o.phones))
    }
}

/// `mela timers`: Chetan's measurement of one structure. One structure,
/// one size, in a process of its own, so its memory can be read alone.
fn timers(o: &Opts) -> Result<(), String> {
    let kind = match o.timers.as_deref() {
        None => Kind::Wheel,
        Some(k) => Kind::parse(k).ok_or("--timers: list, heap or wheel")?,
    };
    if o.held == 0 || o.ops == 0 {
        return Err("--held and --ops from 1".into());
    }
    let resident = || resident_kib().unwrap_or(0);
    let m = timer::measure(kind, o.held, o.ops, &resident);
    let (before, after) = m.memory;
    let name = kind.name();
    let say = |what: String| println!("mela timers: {name}: {what}");
    say(format!(
        "{} timers held, due at random over the next {} s, built in {:.3} ms",
        o.held,
        timer::SPAN / 1000,
        m.build_ms
    ));
    say(format!("add {} more: {:.1} ns each", o.ops, m.add_ns));
    say(format!(
        "cancel those {}: {:.1} ns each",
        o.ops, m.cancel_ns
    ));
    say(format!(
        "fire the first {} to come due (the clock moving 1 ms at a time, to \
         {} ms): {:.1} ns each; moved down a level: {}",
        o.ops.min(o.held),
        m.fired_by,
        m.fire_ns,
        m.moved
    ));
    let grew = after.saturating_sub(before) * 1024;
    say(format!(
        "memory by its own count: {} bytes, {:.1} bytes a timer; resident \
         memory grew by {} KiB while it was built, {:.1} bytes a timer",
        m.bytes,
        m.bytes as f64 / o.held as f64,
        grew / 1024,
        grew as f64 / o.held as f64
    ));
    Ok(())
}

/// `mela clocks`: once a second, the time of day and the seconds since
/// the start by both clocks, and a 10-second timer kept on each: what each
/// says is left. Set the machine's clock while it runs to see the
/// difference.
fn clocks(o: &Opts) -> Result<(), String> {
    let secs = o.for_secs.unwrap_or(8);
    let (wall0, mono0) = (SystemTime::now(), Instant::now());
    let due = 10.0;
    let hms = |t: SystemTime| {
        let s = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        format!("{:02}:{:02}:{:02}", s / 3600 % 24, s / 60 % 60, s % 60)
    };
    println!(
        "mela clocks: started at {} (UTC); a timer for {due:.0} s set on \
         each clock",
        hms(wall0)
    );
    for k in 1..=secs {
        thread::sleep(Duration::from_secs(k).saturating_sub(mono0.elapsed()));
        let wall = SystemTime::now();
        let by_wall = match wall.duration_since(wall0) {
            Ok(d) => d.as_secs_f64(),
            Err(e) => -e.duration().as_secs_f64(), // the clock went back
        };
        let by_mono = mono0.elapsed().as_secs_f64();
        println!(
            "mela clocks: time of day {}; since the start: by the time of \
             day {by_wall:.3} s, by the monotonic clock {by_mono:.3} s; \
             the timer is due in {:.3} s by the time of day, {:.3} s by \
             the monotonic clock",
            hms(wall),
            due - by_wall,
            due - by_mono
        );
    }
    Ok(())
}

/// Chapter 7: who does the jobs, from `--workers N` or `--thread-per-job`.
fn back_room(o: &Opts) -> Option<Workers> {
    match (o.workers, o.thread_per_job) {
        (Some(n), _) => Some(Workers::Fixed(n)),
        (None, true) => Some(Workers::PerJob),
        (None, false) => None,
    }
}

fn wake_how(o: &Opts) -> Result<How, String> {
    match o.wake.as_deref() {
        None => Ok(How::best()),
        Some(w) => {
            let how = How::parse(w).ok_or("--wake: pipe, eventfd or user")?;
            match (how, KERNEL) {
                (How::EventFd, "kqueue") => {
                    Err("--wake eventfd: Linux only; here, pipe or user".into())
                }
                (How::User, "epoll") => Err(
                    "--wake user: kqueue (the Mac) only; here, pipe or eventfd"
                        .into(),
                ),
                _ => Ok(how),
            }
        }
    }
}

fn jobs_max_said(o: &Opts) -> String {
    match o.jobs_max {
        Some(n) => format!("; at most {n} jobs waiting, then stop reading"),
        None => String::new(),
    }
}

/// `mela crowd`: Chetan's phones that talk without a pause: each sends the
/// announcement (or, `--ping`, an empty message) again as soon as its reply
/// is back. Then the count: messages a second, and each one's time back.
fn crowd(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let phones = if o.phones_set { o.phones } else { 16 };
    let secs = o.for_secs.unwrap_or(5) as f64;
    if phones == 0 {
        return Err("--phones from 1".into());
    }
    let line: &[u8] = if o.ping { b"" } else { echo::GUDIYA.as_bytes() };
    let mut took = messages::crowd(at, phones, secs, line)
        .map_err(|e| format!("{at}: {e}"))?;
    took.sort();
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let n = took.len();
    let what = if o.ping { "pings" } else { "messages" };
    println!(
        "Chetan's count: {phones} phones connected, each sending again as \
         soon as its reply came, for {secs:.0} s"
    );
    println!(
        "Chetan's count: {n} {what} back: {:.1} a second; each back in: \
         median {:.3} ms, lowest {:.3} ms, highest {:.3} ms",
        n as f64 / secs,
        (ms(took[(n - 1) / 2]) + ms(took[n / 2])) / 2.0,
        ms(took[0]),
        ms(took[n - 1])
    );
    Ok(())
}

/// `mela jobs`: Chetan's measurement of the work that blocks, done by the
/// loop's own thread, by a pool of workers, or by a thread each.
fn jobs(o: &Opts) -> Result<(), String> {
    let kind = o
        .job
        .as_deref()
        .and_then(pool::Kind::parse)
        .ok_or("--job: fsync, read, lookup or hash")?;
    if o.workers.is_some() && o.thread_per_job || o.workers == Some(0) {
        return Err("one of --workers N (from 1) and --thread-per-job".into());
    }
    let n = o.jobs.unwrap_or(match kind {
        pool::Kind::Lookup => 20,
        _ => 200,
    });
    if n == 0 {
        return Err("--jobs from 1".into());
    }
    let file =
        std::path::PathBuf::from(o.file.as_deref().unwrap_or("mela-jobs.tmp"));
    let who = back_room(o);
    let how = wake_how(o)?;
    let say = |what: String| println!("mela jobs: {}: {what}", kind.name());
    say(format!("{n} jobs, each: {}", kind.what()));
    // A file has no lamp: the kernel's readiness says nothing about the disk.
    if kind == pool::Kind::Read || kind == pool::Kind::Fsync {
        std::fs::write(&file, echo::GUDIYA).map_err(|e| e.to_string())?;
        let f = std::fs::File::open(&file).map_err(|e| e.to_string())?;
        let mut poller =
            mela::poller::Poller::new(4).map_err(|e| e.to_string())?;
        let said = match poller.watch(f.as_raw_fd(), Trigger::Level) {
            Err(e) => format!("{KERNEL} will not watch a file: {e}"),
            Ok(()) => match poller.wait(0) {
                Ok(1) => format!(
                    "{KERNEL} says a file is lit at once, with {} bytes \
                     waiting, before anything is read from the disk",
                    poller.lit(0).waiting.unwrap_or(0)
                ),
                Ok(k) => format!("{KERNEL} handed back {k} lit lines"),
                Err(e) => e.to_string(),
            },
        };
        say(said);
    }
    let run = pool::measure_jobs(kind, who, n, &file, how);
    let _ = std::fs::remove_file(&file);
    let run = run.map_err(|e| e.to_string())?;
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let med = |v: &mut Vec<Duration>| -> (f64, f64, f64) {
        v.sort();
        let k = v.len();
        if k == 0 {
            return (0.0, 0.0, 0.0);
        }
        (
            (ms(v[(k - 1) / 2]) + ms(v[k / 2])) / 2.0,
            ms(v[0]),
            ms(v[k - 1]),
        )
    };
    let mut took = run.took.clone();
    let (m, lo, hi) = med(&mut took);
    let total = ms(run.total);
    let rate = run.took.len() as f64 / run.total.as_secs_f64();
    let who_said = match who {
        None => "in the loop's own thread, one after another".to_string(),
        Some(Workers::Fixed(k)) => format!(
            "{k} worker{}, waking the loop with {}",
            if k == 1 { "" } else { "s" },
            how.name()
        ),
        Some(Workers::PerJob) => {
            format!("a thread per job, waking the loop with {}", how.name())
        }
    };
    say(format!(
        "{who_said}: each took median {m:.3} ms (lowest {lo:.3}, highest \
         {hi:.3}); {} in {total:.1} ms: {rate:.1} a second",
        run.took.len()
    ));
    if who.is_some() {
        let mut waited = run.waited.clone();
        let mut back = run.back.clone();
        let (w, _, _) = med(&mut waited);
        let (b, _, bhi) = med(&mut back);
        say(format!(
            "waited in the queue median {w:.3} ms; from handed over to back \
             in the loop: median {b:.3} ms, the last {bhi:.3} ms; the loop \
             woke {} times; threads at the most: {} (the loop's own \
             included); resident {} KiB before, {} KiB at the most",
            run.wakeups, run.threads_most, run.resident.0, run.resident.1
        ));
    } else {
        say(format!(
            "while it does them, the loop waits on nothing else: at most \
             {:.0} messages a second at the median",
            1000.0 / m
        ));
    }
    if run.refused > 0 {
        say(format!(
            "{} jobs could not be started: {}",
            run.refused,
            run.first_error.unwrap_or_default()
        ));
        return Err(format!("{} jobs could not be started", run.refused));
    }
    Ok(())
}

/// `mela wake`: the cost of one wake-up, one way, `--times` times.
fn wake(o: &Opts) -> Result<(), String> {
    let how = wake_how(o)?;
    let times = if o.times > 0 { o.times } else { 2000 };
    let mut m = waker::measure(how, times).map_err(|e| e.to_string())?;
    m.back.sort();
    m.call.sort();
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    let med = |v: &[Duration]| {
        let k = v.len();
        (us(v[(k - 1) / 2]) + us(v[k / 2])) / 2.0
    };
    println!(
        "mela wake: {}: {times} wake-ups; from the wake to the loop's wait \
         returning: median {:.1} µs (lowest {:.1}, highest {:.1}); the wake \
         itself, in the other thread: median {:.1} µs; the loop found {} \
         wakes",
        how.name(),
        med(&m.back),
        us(m.back[0]),
        us(m.back[times - 1]),
        med(&m.call),
        m.found
    );
    Ok(())
}

/// `mela http`: the HTTP/1.1 server, on `--ports` ports from `--port` up.
fn http(at: SocketAddr, o: &Opts) -> Result<(), String> {
    echo::set_name("http");
    if o.ports == 0 || o.workers == Some(0) {
        return Err("--ports and --workers from 1".into());
    }
    let secs = |s: Option<f64>, name: &str| match s {
        Some(s) if !(s > 0.0 && s < 1e6) => Err(format!("{name}: 0 to 1e6")),
        Some(s) => Ok(Some((s * 1000.0).round() as u64)),
        None => Ok(None),
    };
    let opts = mela::http::Options {
        root: o.root.as_deref().unwrap_or("ch09-http/www").into(),
        idle: secs(o.idle, "--idle")?,
        header_time: secs(o.header_time, "--header-time")?,
        workers: o.workers.unwrap_or(4),
        sndbuf: o.sndbuf,
        show: o.show,
    };
    if !opts.root.is_dir() {
        return Err(format!(
            "{}: no such folder (--root)",
            opts.root.display()
        ));
    }
    let mut listeners = Vec::new();
    for k in 0..o.ports {
        let port = at.port().checked_add(k).ok_or("--ports: past 65535")?;
        let a = SocketAddr::new(at.ip(), port);
        listeners.push(TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?);
    }
    let clock = |ms: Option<u64>| match ms {
        Some(ms) => format!("{:.0} s", ms as f64 / 1000.0),
        None => "none".to_string(),
    };
    let ports = if o.ports == 1 {
        String::new()
    } else {
        format!(" to {}", at.port() + o.ports - 1)
    };
    echo::say(&format!(
        "http on {at}{ports}, {KERNEL} underneath; files from {}, read in \
         the back room ({} workers); idle timeout: {}; head deadline: {}",
        opts.root.display(),
        opts.workers,
        clock(opts.idle),
        clock(opts.header_time)
    ));
    mela::http::serve(listeners, opts).map_err(|e| e.to_string())
}

/// Times in ms: the median, the 99th percentile (nearest rank) and the
/// highest, from a sorted list.
fn spread(took: &[Duration]) -> (f64, f64, f64) {
    let ms = |d: Duration| d.as_secs_f64() * 1000.0;
    let n = took.len();
    let median = (ms(took[(n - 1) / 2]) + ms(took[n / 2])) / 2.0;
    let rank = (n * 99).div_ceil(100).max(1);
    (median, ms(took[rank - 1]), ms(took[n - 1]))
}

/// `mela load --http PATH`: Chetan's HTTP phones, each asking for the
/// page again as soon as its reply is whole, on the same line.
fn hammer(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let path = o.http.as_deref().unwrap_or("/");
    let phones = if o.phones_set { o.phones } else { 100 };
    let secs = o.for_secs.unwrap_or(5) as f64;
    if phones == 0 || !path.starts_with('/') {
        return Err("--phones from 1, and a PATH that starts with /".into());
    }
    let mut h = mela::http::hammer(at, path, phones, secs);
    h.took.sort();
    println!(
        "Chetan's count: {} phones connected, each asking GET {path} again \
         as soon as its reply was whole, for {secs:.0} s",
        phones - h.failed
    );
    if h.took.is_empty() {
        return Err(format!(
            "no replies: {}",
            h.first_error.unwrap_or_default()
        ));
    }
    let (median, p99, highest) = spread(&h.took);
    println!(
        "Chetan's count: {} replies, {} of them not 200 OK: {:.1} a second; \
         each back in: median {median:.3} ms, 99th percentile {p99:.3} ms, \
         highest {highest:.3} ms; {} phones failed",
        h.took.len(),
        h.not_ok,
        h.took.len() as f64 / secs,
        h.failed
    );
    if let Some(e) = &h.first_error {
        println!("Chetan's count: first error: {e}");
    }
    if h.failed > 0 || h.not_ok > 0 {
        return Err(format!("{} phones failed", h.failed));
    }
    Ok(())
}

/// `mela drip`: phones that send a request one byte every `--every` ms,
/// and how long the server kept each one.
fn drip(at: SocketAddr, o: &Opts) -> Result<(), String> {
    use mela::http::Dripped;
    let phones = if o.phones_set { o.phones } else { 1 };
    let every = o.every_ms.unwrap_or(5000);
    let secs = o.for_secs.unwrap_or(60) as f64;
    if phones == 0 || every == 0 {
        return Err("--phones and --every from 1".into());
    }
    println!(
        "Chetan's count: {phones} phones, each sending a {}-byte request \
         one byte every {every} ms, for {secs:.0} s",
        mela::http::DRIP.len()
    );
    let ends = mela::http::drip(at, phones, Duration::from_millis(every), secs);
    let mut gone = Vec::new();
    let (mut held, mut refused, mut status) = (Vec::new(), 0, Vec::new());
    for e in &ends {
        match e {
            Dripped::HungUp {
                secs,
                status: s,
                sent,
            } => {
                gone.push((Duration::from_secs_f64(*secs), *sent));
                status.extend(*s);
            }
            Dripped::Held { sent } => held.push(*sent),
            Dripped::Refused(_) => refused += 1,
        }
    }
    println!(
        "Chetan's count: {} connected, {refused} refused; {} hung up on by \
         the server ({} of them sent a reply first: {}); {} still on the \
         line after {secs:.0} s",
        phones - refused,
        gone.len(),
        status.len(),
        status.first().map_or("none".to_string(), |s| {
            format!("{s} {}", mela::http::reason(*s))
        }),
        held.len()
    );
    if !gone.is_empty() {
        gone.sort();
        let took: Vec<Duration> = gone.iter().map(|g| g.0).collect();
        let (median, _, highest) = spread(&took);
        let sent: Vec<usize> = gone.iter().map(|g| g.1).collect();
        println!(
            "Chetan's count: hung up on after: median {:.3} s, lowest {:.3} \
             s, highest {:.3} s from the first byte; bytes sent before: \
             {} to {}",
            median / 1000.0,
            took[0].as_secs_f64(),
            highest / 1000.0,
            sent.iter().min().unwrap_or(&0),
            sent.iter().max().unwrap_or(&0)
        );
    }
    if !held.is_empty() {
        println!(
            "Chetan's count: the phones still on the line had sent {} to {} \
             bytes each",
            held.iter().min().unwrap_or(&0),
            held.iter().max().unwrap_or(&0)
        );
    }
    Ok(())
}

/// `mela broker`: publish and subscribe, in Redis's protocol.
fn broker(at: SocketAddr, o: &Opts) -> Result<(), String> {
    use mela::broker::MB;
    echo::set_name("broker");
    if o.ports == 0 {
        return Err("--ports from 1".into());
    }
    let soft_for = match o.soft_for {
        Some(s) if !(s > 0.0 && s < 1e6) => {
            return Err("--soft-for: 0 to 1e6 seconds".into());
        }
        Some(s) => (s * 1000.0).round() as u64,
        None => 60_000,
    };
    let opts = mela::broker::Options {
        hard: o.hard.unwrap_or(32 * MB),
        soft: o.soft.unwrap_or(8 * MB),
        soft_for,
        copy: o.copy,
        sndbuf: o.sndbuf,
        show: o.show,
    };
    let mut listeners = Vec::new();
    for k in 0..o.ports {
        let port = at.port().checked_add(k).ok_or("--ports: past 65535")?;
        let a = SocketAddr::new(at.ip(), port);
        let l = TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?;
        // 100,000 phones call at once: a queue of 65,535, as Redis's
        // server gets with --tcp-backlog 65535 (sys/connect.rs).
        mela::sys::connect::waiting_room(&l, 65535)
            .map_err(|e| format!("{a}: listen: {e}"))?;
        listeners.push(l);
    }
    let ports = if o.ports == 1 {
        String::new()
    } else {
        format!(" to {}", at.port() + o.ports - 1)
    };
    let limit = |b: usize| match b {
        0 => "none".to_string(),
        b if b % MB == 0 => format!("{} MiB", b / MB),
        b => format!("{b} bytes"),
    };
    echo::say(&format!(
        "broker on {at}{ports}, {KERNEL} underneath; a message is {}; a \
         subscriber's queue: hard limit {}, soft limit {} for {:.0} s",
        if opts.copy {
            "copied into each subscriber's queue"
        } else {
            "made once and shared by the queues"
        },
        limit(opts.hard),
        limit(opts.soft),
        soft_for as f64 / 1000.0
    ));
    mela::broker::serve(listeners, opts).map_err(|e| e.to_string())
}

/// The middle of a sorted list.
fn middle(v: &[f64]) -> f64 {
    let n = v.len();
    (v[(n - 1) / 2] + v[n / 2]) / 2.0
}

/// `mela fanout`: Chetan's subscribers time one announcement.
fn fanout(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let phones = if o.phones_set { o.phones } else { 1000 };
    let readers = o.readers.unwrap_or(2);
    let times = if o.times > 0 { o.times } else { 5 };
    if phones == 0 || readers == 0 || o.from_ips > 254 {
        return Err("--phones and --readers from 1; --from-ips 0 to 254".into());
    }
    let payload = match &o.text {
        Some(t) => t.as_bytes().to_vec(),
        None => echo::photo(),
    };
    let what = match &o.text {
        Some(_) => format!("a {}-byte text", payload.len()),
        None => format!("the photo, {} bytes", payload.len()),
    };
    let from = if o.from_ips > 0 {
        format!(", calling from 127.1.0.1 to 127.1.0.{}", o.from_ips)
    } else {
        String::new()
    };
    println!(
        "Chetan's count: {phones} phones subscribing to {} on {at}, read by \
         {readers} threads{from}; then {what}, published {times} times",
        mela::broker::CHANNEL
    );
    let f =
        mela::broker::fanout(at, o.from_ips, phones, readers, times, &payload)
            .map_err(|e| e.to_string())?;
    println!(
        "Chetan's count: {} subscribed, {} failed, in {:.1} s{}",
        f.connected,
        f.failed,
        f.subscribe_secs,
        f.first_error
            .as_ref()
            .map_or(String::new(), |e| format!("; first error: {e}"))
    );
    let mut lasts = Vec::new();
    for (k, r) in f.runs.iter().enumerate() {
        if r.ms.is_empty() {
            println!("Chetan's count: publish {}: nobody had it", k + 1);
            continue;
        }
        let last = r.ms[r.ms.len() - 1];
        lasts.push(last);
        println!(
            "Chetan's count: publish {}: the reply said {}; {} phones had \
             the whole message, {} did not; the first after {:.3} ms, the \
             median phone after {:.3} ms, the last after {:.3} ms",
            k + 1,
            r.reply,
            r.ms.len(),
            r.missing,
            r.ms[0],
            middle(&r.ms),
            last
        );
        // Chapter 16: when the photo reached each lakh of phones.
        let lakhs: Vec<String> = (1..=r.ms.len() / 100_000)
            .map(|k| format!("{:.0}", r.ms[k * 100_000 - 1]))
            .collect();
        if lakhs.len() > 1 {
            println!(
                "Chetan's count: publish {}: every 100000th phone had it \
                 after (ms): {}",
                k + 1,
                lakhs.join(" ")
            );
        }
    }
    if lasts.len() == f.runs.len() && !lasts.is_empty() {
        let mut s = lasts.clone();
        s.sort_by(f64::total_cmp);
        println!(
            "Chetan's count: the last phone, all runs: the median of the \
             runs {:.3} ms ({:.3} to {:.3})",
            middle(&s),
            s[0],
            s[s.len() - 1]
        );
    }
    if !f.pings.is_empty() {
        println!(
            "Chetan's count: meanwhile one more phone asked PING every \
             millisecond: {} PONGs, each back after median {:.3} ms, the \
             longest {:.3} ms",
            f.pings.len(),
            middle(&f.pings),
            f.pings[f.pings.len() - 1]
        );
    }
    let short = f.runs.iter().any(|r| r.missing > 0) || f.failed > 0;
    if short {
        return Err("not every phone had every message".into());
    }
    Ok(())
}

/// `mela slow`: the phone that never reads, and how long it is kept.
fn slow(at: SocketAddr, o: &Opts) -> Result<(), String> {
    let photos = o.photos.unwrap_or(2000);
    let every = o.every_ms.unwrap_or(1000);
    let secs = o.for_secs.unwrap_or(90) as f64;
    let rcvbuf = o.rcvbuf.unwrap_or(4096);
    println!(
        "Chetan's count: one phone subscribes to {} on {at} and never \
         reads (its kernel's room: {rcvbuf} bytes); another publishes up to \
         {photos} photos, then Gudiya's text every {every} ms, for at most \
         {secs:.0} s, until a reply says 0",
        mela::broker::CHANNEL
    );
    let s = mela::broker::slow(
        at,
        rcvbuf,
        photos,
        Duration::from_millis(every),
        secs,
        &echo::photo(),
        echo::GUDIYA.as_bytes(),
    )
    .map_err(|e| e.to_string())?;
    println!(
        "Chetan's count: {} photos and {} texts reached the slow phone's \
         queue",
        s.photos, s.texts
    );
    match (s.cut_after, s.after_photos) {
        (Some(c), Some(a)) => println!(
            "Chetan's count: the reply said 0 after {c:.3} s: the slow phone \
             was cut off, {a:.3} s after the last photo"
        ),
        _ => println!("Chetan's count: the slow phone was never cut off"),
    }
    println!(
        "Chetan's count: reading at last, the slow phone found {} bytes; \
         its line {}",
        s.read_later,
        if s.ended {
            "had ended"
        } else {
            "was still open"
        }
    );
    Ok(())
}

// --- Chapter 11: the database, the power cut, and Chetan's PG phones ---

/// The options of `mela db`, `mela powercut` and `mela load --db`: NAME
/// VALUE pairs and a few lone flags.
struct DbOpts {
    pairs: Vec<(String, String)>,
    flags: Vec<String>,
}

fn db_opts(args: &[String], lone: &[&str]) -> Result<DbOpts, String> {
    let mut o = DbOpts {
        pairs: Vec::new(),
        flags: Vec::new(),
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if lone.contains(&a.as_str()) {
            o.flags.push(a.clone());
        } else if a.starts_with("--") {
            let v = it.next().ok_or(format!("{a}: a value"))?;
            o.pairs.push((a.clone(), v.clone()));
        } else {
            return Err(format!("unknown {a}"));
        }
    }
    Ok(o)
}

impl DbOpts {
    fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn num<T: std::str::FromStr>(
        &self,
        name: &str,
        or: T,
    ) -> Result<T, String> {
        self.get(name).map_or(Ok(or), |v| {
            v.parse().map_err(|_| format!("{name}: not a number: {v}"))
        })
    }

    fn has(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| f == flag)
    }

    fn check(&self, known: &[&str]) -> Result<(), String> {
        match self
            .pairs
            .iter()
            .find(|(k, _)| !known.contains(&k.as_str()))
        {
            Some((k, _)) => Err(format!("unknown {k}")),
            None => Ok(()),
        }
    }

    /// `--port` (2354, env.sh's PORT_DB) and `--ports`: the addresses.
    fn addrs(&self) -> Result<Vec<SocketAddr>, String> {
        let port: u16 = self.num("--port", 2354)?;
        let ports: u16 = self.num("--ports", 1)?;
        if ports == 0 {
            return Err("--ports from 1".into());
        }
        (0..ports)
            .map(|k| {
                let p = port.checked_add(k).ok_or("--ports: past 65535")?;
                Ok(SocketAddr::from(([127, 0, 0, 1], p)))
            })
            .collect()
    }
}

/// `mela db`: the tiny database server, on port 2354.
fn db(args: &[String]) -> Result<(), String> {
    use mela::store::{Commit, log::Sync};
    echo::set_name("db");
    let o = db_opts(args, &["--witness", "--show", "--deadlines"])?;
    o.check(&[
        "--port",
        "--ports",
        "--dir",
        "--max-queue",
        "--shed",
        "--deadline-ms",
        "--max-phones",
        "--max-inbox",
        "--work",
        "--commit",
        "--every",
        "--memtable-kib",
        "--compact-at",
        "--workers",
        "--sync",
        "--shards",
        "--locked",
        "--accept",
        "--shard-port",
    ])?;
    let every: u64 = o.num("--every", 10_000)?;
    let commit = match o.get("--commit").unwrap_or("group") {
        "each" => Commit::Each,
        "group" => Commit::Group,
        "periodic" if every > 0 => Commit::Periodic(every),
        _ => return Err("--commit each, group or periodic".into()),
    };
    let sync = match o.get("--sync").unwrap_or("full") {
        "full" => Sync::Full,
        "plain" => Sync::Plain,
        _ => return Err("--sync full or plain".into()),
    };
    let kib: usize = o.num("--memtable-kib", 4096)?;
    let workers: usize = o.num("--workers", 4)?;
    let compact_at: usize = o.num("--compact-at", 4)?;
    if kib == 0 || workers == 0 || compact_at < 2 {
        return Err(
            "--memtable-kib and --workers from 1, --compact-at 2".into()
        );
    }
    let dir = o.get("--dir").unwrap_or("ch11-database/data");
    let opts = mela::db::Options {
        store: mela::store::Options {
            dir: dir.into(),
            commit,
            memtable_bytes: kib * 1024,
            compact_at,
            sync,
            witness: o.has("--witness"),
            show: o.has("--show"),
        },
        workers,
        show: o.has("--show"),
        rules: shed_rules(&o)?,
        work: o.num("--work", 0)?,
    };
    say_rules(&opts.rules);
    let addrs = o.addrs()?;
    let shards: usize = o.num("--shards", 0)?;
    let locked: usize = o.num("--locked", 0)?;
    if shards > 0 || locked > 0 {
        return db_on_loops(&o, opts, &addrs, shards, locked, dir);
    }
    let mut listeners = Vec::new();
    for a in &addrs {
        let l = TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?;
        // Chapter 10: room for many calls answered but not yet accepted.
        mela::sys::connect::waiting_room(&l, 65535)
            .map_err(|e| format!("{a}: {e}"))?;
        listeners.push(l);
    }
    let ports = if addrs.len() == 1 {
        String::new()
    } else {
        format!(" to {}", addrs[addrs.len() - 1].port())
    };
    let how = match commit {
        Commit::Each => "each write synced alone, then answered".to_string(),
        Commit::Group => "group commit: one sync for every write waiting, \
                          then their answers"
            .to_string(),
        Commit::Periodic(ms) => {
            format!("periodic: answered at once, synced every {ms} ms")
        }
    };
    echo::say(&format!(
        "db on {}{ports}, {KERNEL} underneath; data in {dir}; commit log: \
         {how}{}; memtable {kib} KiB; {workers} workers; {} bytes a line",
        addrs[0],
        if sync == Sync::Plain {
            " (plain fsync, not F_FULLFSYNC)"
        } else {
            ""
        },
        mela::db::line_bytes()
    ));
    mela::db::serve(listeners, opts).map_err(|e| e.to_string())
}

/// Chapter 17: the rules for saying no early, from `--max-queue N`,
/// `--shed newest|oldest`, `--deadlines`, `--deadline-ms MS`,
/// `--max-phones N` and `--max-inbox N`. None given: no rule.
fn shed_rules(o: &DbOpts) -> Result<mela::shed::Rules, String> {
    use mela::shed::{Drop, Rules};
    let opt = |name: &str| -> Result<Option<usize>, String> {
        o.get(name).map(|_| o.num(name, 0)).transpose()
    };
    let drop = match o.get("--shed") {
        Some(s) => Drop::parse(s).ok_or("--shed newest or oldest")?,
        None => Drop::Oldest,
    };
    let r = Rules {
        max_queue: opt("--max-queue")?,
        drop,
        deadlines: o.has("--deadlines"),
        deadline_ms: opt("--deadline-ms")?.map(|ms| ms as u64),
        max_phones: opt("--max-phones")?,
        max_inbox: opt("--max-inbox")?,
    };
    if r.max_queue == Some(0) || r.max_inbox == Some(0) {
        return Err("--max-queue and --max-inbox from 1".into());
    }
    Ok(r)
}

/// One line saying which rules are on.
fn say_rules(r: &mela::shed::Rules) {
    let mut on = Vec::new();
    if let Some(n) = r.max_queue {
        on.push(format!(
            "at most {n} questions waiting a phone, the {} refused",
            match r.drop {
                mela::shed::Drop::Newest => "newest",
                mela::shed::Drop::Oldest => "oldest",
            }
        ));
    }
    if r.deadlines {
        on.push("each question's own deadline honoured".to_string());
    }
    if let Some(ms) = r.deadline_ms {
        on.push(format!("{ms} ms for a question without one"));
    }
    if let Some(n) = r.max_inbox {
        on.push(format!("at most {n} questions in a lane to a shard"));
    }
    if let Some(n) = r.max_phones {
        on.push(format!("at most {n} phones, the next told \"too many\""));
    }
    if on.is_empty() {
        echo::say("shedding: none (each phone's questions wait their turn)");
    } else {
        echo::say(&format!("shedding: {}", on.join("; ")));
    }
}

/// Chapter 15: `mela db --shards N` (one shard of the rows on each of N
/// loops) or `mela db --locked N` (Karan's: N loops, one table behind one
/// lock), with `--accept` and, for shard-aware phones, `--shard-port P`.
fn db_on_loops(
    o: &DbOpts,
    opts: mela::db::Options,
    addrs: &[SocketAddr],
    shards: usize,
    locked: usize,
    dir: &str,
) -> Result<(), String> {
    use mela::cores::{Accept, Plan};
    if shards > 0 && locked > 0 {
        return Err("one of --shards N and --locked N".into());
    }
    let accept = match o.get("--accept") {
        Some(a) => Accept::parse(a)
            .ok_or("--accept shared, exclusive, reuseport or hand")?,
        None => Accept::best(),
    };
    let ports: Vec<_> = addrs
        .iter()
        .filter_map(|a| match a {
            SocketAddr::V4(v4) => Some(*v4),
            _ => None,
        })
        .collect();
    let plan = Plan {
        loops: shards.max(locked),
        accept,
        ports,
        workers: opts.workers,
        report: true,
    };
    let last = addrs[addrs.len() - 1].port();
    let at = if addrs.len() == 1 {
        addrs[0].to_string()
    } else {
        format!("{} to {last}", addrs[0])
    };
    let how = match opts.store.commit {
        mela::store::Commit::Group => "group commit",
        mela::store::Commit::Each => "each write synced alone",
        mela::store::Commit::Periodic(_) => "periodic sync",
    };
    if locked > 0 {
        echo::say(&format!(
            "db on {at}, {KERNEL} underneath; {locked} loops, one table for \
             all of them behind one lock; each loop's commit log in \
             {dir}/loop-N, {how}; accept: {}; {} workers a loop",
            accept.name(),
            opts.workers
        ));
        return mela::db::serve_locked(plan, opts).map_err(|e| e.to_string());
    }
    let shard_port: Option<u16> = o
        .get("--shard-port")
        .map(|_| o.num("--shard-port", 0))
        .transpose()?;
    let own = match shard_port {
        Some(p) => format!(
            "; shard k also alone on port {p} + k ({p} to {})",
            p as usize + shards - 1
        ),
        None => String::new(),
    };
    echo::say(&format!(
        "db on {at}, {KERNEL} underneath; {shards} shards, one loop each; id \
         N belongs to shard N mod {shards}; shard k's store in \
         {dir}/shard-k, {how}; accept: {}{own}; {} workers a shard",
        accept.name(),
        opts.workers
    ));
    let sh = mela::db::Sharding { shard_port };
    mela::db::serve_shards(plan, opts, sh).map_err(|e| e.to_string())
}

/// `mela powercut --dir DIR`: the commit log cut back to what was synced.
fn powercut(args: &[String]) -> Result<(), String> {
    let o = db_opts(args, &[])?;
    o.check(&["--dir"])?;
    let dir = o.get("--dir").ok_or("--dir DIR")?;
    let cut = mela::store::power_cut(std::path::Path::new(dir))
        .map_err(|e| format!("{dir}: {e}"))?;
    for (s, had, kept) in cut {
        println!(
            "mela powercut: segment {s}: {had} bytes written, {kept} synced: \
             {} bytes cut",
            had - kept
        );
    }
    Ok(())
}

/// `mela load --db`: Chetan's phones speaking PostgreSQL's protocol.
fn db_load(args: &[String]) -> Result<(), String> {
    let o = db_opts(
        args,
        &["--db", "--shard-aware", "--open", "--carry", "--series"],
    )?;
    o.check(&[
        "--port",
        "--ports",
        "--phones",
        "--for",
        "--every",
        "--busy",
        "--reads",
        "--first-id",
        "--acked",
        "--check",
        "--pace",
        "--threads",
        "--from-ips",
        "--warm",
        "--patience",
    ])?;
    let to = o.addrs()?;
    let from_ips: usize = o.num("--from-ips", 0)?;
    if from_ips > 254 || cfg!(target_os = "macos") && from_ips > 0 {
        return Err("--from-ips: 0 to 254, Linux only".into());
    }
    // Chapter 15: shard-aware phones ask once where the shards are.
    let shard_aware = if o.has("--shard-aware") {
        let (n, port) =
            mela::pgload::which_shards(to[0]).map_err(|e| e.to_string())?;
        println!(
            "Chetan's tool: {} says {n} shards, shard k alone on port \
             {port} + k; each phone calls the shard that owns its ids",
            to[0]
        );
        Some((n, port))
    } else {
        None
    };
    if let Some(file) = o.get("--check") {
        return db_check(to[0], file);
    }
    let phones: usize = o.num("--phones", 100)?;
    let every: Option<u64> =
        o.get("--every").map(|_| o.num("--every", 0)).transpose()?;
    let busy: usize = o.num("--busy", 0)?;
    let reads: u64 = o.num("--reads", 50)?;
    let secs: f64 = o.num("--for", 10.0)?;
    if phones == 0
        || every == Some(0)
        || reads > 100
        || secs.is_nan()
        || secs <= 0.0
    {
        return Err("--phones and --every from 1, --reads 0 to 100".into());
    }
    if every.is_some() == (busy > 0) {
        return Err("one of --every MS and --busy N".into());
    }
    let acked = o.get("--acked");
    let opts = mela::pgload::Options {
        to,
        phones,
        every,
        busy: busy.min(phones),
        reads_percent: if acked.is_some() { 0 } else { reads },
        secs,
        first_id: o.num("--first-id", 1)?,
        keep_acked: acked.is_some(),
        pace: o.num("--pace", 0)?,
        threads: o.num("--threads", 1)?,
        shard_aware,
        from_ips,
        warm: o.num("--warm", 0.0)?,
        open: o.has("--open"),
        patience_ms: o
            .get("--patience")
            .map(|_| o.num("--patience", 0))
            .transpose()?,
        carry: o.has("--carry"),
    };
    if opts.warm < 0.0 || opts.warm >= secs || opts.warm > 0.0 && busy == 0 {
        return Err("--warm goes with --busy, from 0 to below --for".into());
    }
    if opts.carry && opts.patience_ms.is_none() {
        return Err("--carry writes the phone's patience: --patience MS".into());
    }
    let (series, patience) = (o.has("--series"), opts.patience_ms);
    let how = match every {
        Some(ms) => format!(
            "each phone one query every {ms} ms{} (offered: {:.0} a second)",
            if opts.open { ", answered or not" } else { "" },
            phones as f64 * 1000.0 / ms as f64
        ),
        None => {
            format!("{} phones asking again as soon as answered", opts.busy)
        }
    };
    let mut c = mela::pgload::run(opts).map_err(|e| e.to_string())?;
    println!(
        "Chetan's count: {} phones connected, {} refused; {} ready (startup \
         answered), all in {:.3} s",
        c.connected, c.refused, c.ready, c.connect_secs
    );
    if let Some(e) = &c.first_error {
        println!("Chetan's count: first error: {e}");
    }
    println!(
        "Chetan's count: for {secs:.0} s, {how}; {} inserts and {} point \
         reads sent",
        c.inserts, c.reads
    );
    let ms = |us: u32| us as f64 / 1000.0;
    // The median, the 99th percentile (nearest rank) and the highest.
    let spread = |t: &mut Vec<u32>| {
        t.sort_unstable();
        let n = t.len();
        if n == 0 {
            return "none".to_string();
        }
        format!(
            "median {:.3} ms, 99th percentile {:.3} ms, highest {:.3} ms",
            ms(t[(n - 1) / 2]),
            ms(t[(n * 99).div_ceil(100).max(1) - 1]),
            ms(t[n - 1])
        )
    };
    println!(
        "Chetan's count: {} answered ({:.1} a second), {} errors, {} late \
         (still waiting when their turn came), {} lines lost",
        c.answered,
        c.answered as f64 / c.run_secs.max(1e-9),
        c.errors,
        c.late,
        c.lost_lines
    );
    // Chapter 16: the average too, the time Little's rule works with.
    let average = if c.took_us.is_empty() {
        0.0
    } else {
        c.took_us.iter().map(|&u| u as f64).sum::<f64>()
            / c.took_us.len() as f64
            / 1000.0
    };
    println!(
        "Chetan's count: each answered in: {}; average {average:.3} ms",
        spread(&mut c.took_us)
    );
    println!(
        "Chetan's count: inserts: {}; point reads: {}",
        spread(&mut c.insert_us),
        spread(&mut c.read_us)
    );
    // Chapter 16: the window after the warm-up, with the average wait
    // that Little's rule works with.
    if c.window_secs > 0.0 && !c.window_us.is_empty() {
        let n = c.window_us.len() as f64;
        let average =
            c.window_us.iter().map(|&u| u as f64).sum::<f64>() / n / 1000.0;
        println!(
            "Chetan's count: from second {:.0} to second {secs:.0}: {} \
             answered ({:.1} a second); each answered in: average {:.3} ms, \
             {}",
            secs - c.window_secs,
            c.window_answered,
            c.window_answered as f64 / c.window_secs,
            average,
            spread(&mut c.window_us)
        );
    }
    println!(
        "Chetan's tool: {} thread{}, {:.2} CPU-seconds in {:.1} s ({:.1}% \
         of a core); resident {} KiB",
        c.threads,
        if c.threads == 1 { "" } else { "s" },
        c.cpu_secs,
        c.run_secs,
        100.0 * c.cpu_secs / c.run_secs.max(1e-9),
        c.resident_kib
    );
    if let Some(ms) = patience {
        overload_count(&mut c, ms, series);
    }
    if let Some(file) = acked {
        let mut s = String::with_capacity(c.acked.len() * 8);
        for id in &c.acked {
            s.push_str(&format!("{id}\n"));
        }
        std::fs::write(file, s).map_err(|e| format!("{file}: {e}"))?;
        println!(
            "Chetan's count: {} inserts acknowledged, their ids in {file}",
            c.acked.len()
        );
    }
    Ok(())
}

/// Chapter 17: the overload run's count. Second by second (with
/// `--series`): the questions sent, the answers in time, too late,
/// refused and cancelled, and the wait of that second's answers. Then
/// the goodput: answers in time, a second, over the seconds that sent.
fn overload_count(c: &mut mela::pgload::Counted, patience: u64, series: bool) {
    let ms = |us: u32| us as f64 / 1000.0;
    let pick =
        |t: &[u32], pc: usize| t[(t.len() * pc).div_ceil(100).max(1) - 1];
    if series {
        for (i, s) in c.seconds.iter_mut().enumerate() {
            s.waits.sort_unstable();
            let waits = if s.waits.is_empty() {
                "no answers".to_string()
            } else {
                format!(
                    "wait: median {:.1} ms, 99th percentile {:.1} ms",
                    ms(pick(&s.waits, 50)),
                    ms(pick(&s.waits, 99))
                )
            };
            println!(
                "second {:>2}: sent {}, answered in time {}, too late {}, \
                 refused {}, cancelled {}; {waits}",
                i + 1,
                s.sent,
                s.in_time,
                s.too_late,
                s.busy,
                s.cancelled
            );
        }
    }
    let secs = c.send_secs.max(1e-9);
    let inside: u64 = c
        .seconds
        .iter()
        .take(secs.ceil() as usize)
        .map(|s| s.in_time)
        .sum();
    c.in_time_us.sort_unstable();
    let fast = if c.in_time_us.is_empty() {
        "none".to_string()
    } else {
        format!(
            "median {:.3} ms, 99th percentile {:.3} ms",
            ms(pick(&c.in_time_us, 50)),
            ms(pick(&c.in_time_us, 99))
        )
    };
    let refused = c.busy + c.cancelled;
    println!(
        "Chetan's count: patience {patience} ms; answered in time {}, too \
         late {}; refused {} (busy {}, cancelled past their deadline {}); \
         no answer by the end {}; turned away at the door {}",
        c.in_time,
        c.too_late,
        refused,
        c.busy,
        c.cancelled,
        c.unanswered,
        c.turned_away
    );
    println!(
        "Chetan's count: goodput {:.1} answers in time a second, over the \
         {:.1} s the phones asked ({:.1}% of the questions sent); refused \
         {:.1}% of them",
        inside as f64 / secs,
        secs,
        100.0 * c.in_time as f64 / c.sent.max(1) as f64,
        100.0 * refused as f64 / c.sent.max(1) as f64
    );
    println!("Chetan's count: the answers in time: {fast}");
}

/// `mela load --db --check FILE`: after a restart, which acknowledged ids
/// are in the table.
fn db_check(to: SocketAddr, file: &str) -> Result<(), String> {
    let acked: Vec<i64> = std::fs::read_to_string(file)
        .map_err(|e| format!("{file}: {e}"))?
        .lines()
        .filter_map(|l| l.parse().ok())
        .collect();
    let mut ids = mela::pgload::every_id(to).map_err(|e| e.to_string())?;
    ids.sort_unstable();
    let found = acked
        .iter()
        .filter(|id| ids.binary_search(id).is_ok())
        .count();
    println!(
        "Chetan's count: acknowledged before the crash: {}; in the table \
         after the restart: {found}; lost: {}; rows in the table: {} ({} \
         written but never acknowledged)",
        acked.len(),
        acked.len() - found,
        ids.len(),
        ids.len().saturating_sub(found)
    );
    Ok(())
}

// --- Chapter 12: Chetan's phones for any echo server ---

/// `mela load --echo`: phones that send Gudiya's announcement as a message
/// and wait for it back, from any echo server; with `--watch PID`, the
/// server's memory and CPU between the parts of the run.
fn echo_load(args: &[String]) -> Result<(), String> {
    let o = db_opts(args, &["--echo", "--mixed"])?;
    o.check(&[
        "--port",
        "--ports",
        "--phones",
        "--from-ips",
        "--pace",
        "--quiet",
        "--every",
        "--busy",
        "--for",
        "--threads",
        "--watch",
    ])?;
    let mixed = o.has("--mixed");
    let port: u16 = o.num("--port", 2300)?;
    let to = DbOpts {
        pairs: vec![("--port".into(), port.to_string())]
            .into_iter()
            .chain(o.get("--ports").map(|v| ("--ports".into(), v.into())))
            .collect(),
        flags: Vec::new(),
    }
    .addrs()?;
    let phones: usize = o.num("--phones", 100)?;
    let every: Option<u64> =
        o.get("--every").map(|_| o.num("--every", 0)).transpose()?;
    let busy: usize = o.num("--busy", 0)?;
    let secs: f64 = o.num("--for", 10.0)?;
    let quiet: f64 = o.num("--quiet", 3.0)?;
    let from_ips: usize = o.num("--from-ips", 0)?;
    if phones == 0
        || every == Some(0)
        || from_ips > 254
        || !(secs > 0.0 && quiet >= 0.0)
    {
        return Err("--phones and --every from 1, --from-ips 0 to 254, \
                    --for above 0"
            .into());
    }
    if cfg!(target_os = "macos") && from_ips > 0 {
        return Err(
            "--from-ips: Linux only (the Mac has 127.0.0.1 alone)".into()
        );
    }
    let watch: Option<u32> =
        o.get("--watch").map(|_| o.num("--watch", 0)).transpose()?;
    let opts = mela::echoload::Options {
        to,
        phones,
        from_ips,
        pace: o.num("--pace", 64)?,
        quiet,
        every,
        busy: busy.min(phones),
        secs,
        threads: o.num("--threads", 1)?,
        watch,
        mixed,
    };
    if mixed && (every.is_none() || busy == 0) {
        return Err("--mixed goes with --every MS and --busy N".into());
    }
    let c = mela::echoload::run(opts.clone()).map_err(|e| e.to_string())?;
    println!(
        "Chetan's count: {} phones connected, {} refused; {} answered their \
         first message ({} bytes), all in {:.3} s",
        c.connected,
        c.refused,
        c.answered_first,
        mela::echoload::message().len(),
        c.connect_secs
    );
    if let Some(e) = &c.first_error {
        println!("Chetan's count: first error: {e}");
    }
    let kib = |k: u64| k as f64;
    if let (Some(b), Some(q)) = (c.server_before, c.server_quiet) {
        let per = (kib(q.resident_kib) - kib(b.resident_kib)) * 1024.0
            / c.connected.max(1) as f64;
        println!(
            "The server held: {} KiB before the first call, {} KiB with {} \
             quiet phones: {per:.0} bytes a phone; {} thread{}",
            b.resident_kib,
            q.resident_kib,
            c.connected,
            q.threads,
            if q.threads == 1 { "" } else { "s" }
        );
    }
    // Chapter 16: the server's CPU while every phone was quiet.
    if let (Some(a), Some(b)) = (c.server_quiet_start, c.server_quiet)
        && quiet > 0.0
    {
        let cpu = (b.cpu - a.cpu).as_secs_f64();
        println!(
            "The server, quiet: {:.2}% of one core ({cpu:.2} CPU-seconds in \
             {quiet:.0} s)",
            100.0 * cpu / quiet
        );
    }
    for (name, part) in [("steady", &c.steady), ("busy", &c.busy)] {
        let Some(p) = part else { continue };
        let how = if name == "steady" && mixed {
            let ms = opts.every.unwrap_or(1);
            let quiet = c.connected.saturating_sub(opts.busy);
            format!(
                "{} busy phones sending again as soon as answered, and {quiet} \
                 steady phones each one message every {ms} ms (offered {:.0} \
                 a second)",
                opts.busy,
                quiet as f64 * 1000.0 / ms as f64
            )
        } else if name == "steady" {
            let ms = opts.every.unwrap_or(1);
            format!(
                "each phone one message every {ms} ms (offered {:.0} a \
                 second)",
                c.connected as f64 * 1000.0 / ms as f64
            )
        } else {
            format!("{} phones sending again as soon as answered", opts.busy)
        };
        println!(
            "Chetan's count: {name}, for {:.0} s, {how}: {} sent, {} answered \
             ({:.1} a second), {} late",
            p.secs,
            p.sent,
            p.answered,
            p.answered as f64 / p.secs,
            p.late
        );
        if mixed && name == "steady" {
            println!(
                "Chetan's count: busy phones: {} sent, {} answered ({:.1} a \
                 second); the steady phones' times follow",
                p.busy_sent,
                p.busy_answered,
                p.busy_answered as f64 / p.secs
            );
        }
        let mut t = p.took_us.clone();
        t.sort_unstable();
        if let Some(&top) = t.last() {
            let n = t.len();
            let ms = |us: u32| us as f64 / 1000.0;
            println!(
                "Chetan's count: {name}: each back in: median {:.3} ms, 99th \
                 percentile {:.3} ms, highest {:.3} ms",
                ms(t[(n - 1) / 2]),
                ms(t[(n * 99).div_ceil(100).max(1) - 1]),
                ms(top)
            );
        }
        if let Some((a, b)) = p.server {
            let cpu = (b.cpu - a.cpu).as_secs_f64();
            println!(
                "The server, {name}: {:.1}% of one core ({cpu:.2} CPU-seconds \
                 in {:.0} s); {} KiB; {} thread{}",
                100.0 * cpu / p.secs,
                p.secs,
                b.resident_kib,
                b.threads,
                if b.threads == 1 { "" } else { "s" }
            );
        }
    }
    println!(
        "Chetan's count: {} wrong answers, {} lines lost; the tool: {} \
         thread{}, resident {} KiB",
        c.wrong,
        c.lost_lines,
        c.threads,
        if c.threads == 1 { "" } else { "s" },
        c.tool_kib
    );
    Ok(())
}
