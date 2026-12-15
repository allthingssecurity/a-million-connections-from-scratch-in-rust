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
//! network:
//!
//!   mela echo [--port 2300] [--threads | --ask [--sleep MS] [--show]
//!             | --select [--set-bits N] | --poll [--wait MS] [--show]
//!             | --kqueue | --epoll [--edge [--drain]] [--wait MS] [--show]
//!               [--ports N]
//!             | --kqueue | --epoll --messages [--cap BYTES
//!               [--when-full pause|drop]] [--always-writable]
//!               [--sndbuf BYTES] [--show] [--ports N]]
//!   mela call [--port 2300] [--hold SECONDS] [--times N [--every MS]]
//!             [--photo | --framed] [TEXT]
//!   mela load [--port 2300] [--ports N] [--phones N] [--hold SECONDS]
//!             [--framed] (Chetan's tool)
//!   mela weak [--port 2300] [--piece BYTES] [--gap MS] [--read BYTES]
//!             [--read-gap MS] [--for SECONDS]
//!
//! Every server listens on 127.0.0.1 only, so nothing outside this
//! machine can reach it.

use mela::buffer::frame;
use mela::echo;
use mela::event_loop;
use mela::messages::{self, WhenFull};
use mela::nonblocking::{self, Options};
use mela::poller::{KERNEL, Trigger};
use mela::readiness;
use std::net::{SocketAddr, TcpListener};
use std::os::fd::AsRawFd;
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

const USAGE: &str =
    "usage: mela echo [--port P] [--threads | --ask [--sleep MS] [--show]
                 | --select [--set-bits N] | --poll [--wait MS] [--show]
                 | --kqueue | --epoll [--edge [--drain]] [--wait MS] [--show]
                   [--ports N]
                 | --kqueue | --epoll --messages [--cap BYTES
                   [--when-full pause|drop]] [--always-writable]
                   [--sndbuf BYTES] [--show] [--ports N]]
       mela call [--port P] [--hold SECONDS] [--times N [--every MS]]
                 [--photo | --framed] [TEXT]
       mela load [--port P] [--ports N] [--phones N] [--hold SECONDS]
                 [--framed]
       mela weak [--port P] [--piece BYTES] [--gap MS] [--read BYTES]
                 [--read-gap MS] [--for SECONDS]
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
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next().ok_or(format!("{name} needs a value")).cloned()
        };
        match a.as_str() {
            "--port" => o.port = num(&value("--port")?)?,
            "--hold" => o.hold = num(&value("--hold")?)?,
            "--phones" => o.phones = num(&value("--phones")?)?,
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

fn run(args: &[String]) -> Result<(), String> {
    let (cmd, rest) = args.split_first().ok_or(USAGE)?;
    if cmd == "--version" {
        println!("mela {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let o = parse(rest)?;
    let at = SocketAddr::from(([127, 0, 0, 1], o.port));
    match cmd.as_str() {
        "echo" => serve(at, &o),
        "call" => call(at, &o),
        "load" => load(at, &o),
        "weak" => weak(at, &o),
        _ => Err(USAGE.into()),
    }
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
    let for_messages = o.cap.is_some()
        || o.when_full.is_some()
        || o.always_writable
        || o.sndbuf.is_some();
    if o.messages && !lit || for_messages && !o.messages {
        return Err("--messages goes with --kqueue or --epoll; --cap, \
                    --when-full, --always-writable and --sndbuf with \
                    --messages"
            .into());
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
        listeners.push(TcpListener::bind(a).map_err(|e| format!("{a}: {e}"))?);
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
    echo::say(&format!(
        "listening on {at}{ports}, file descriptor {}, {KERNEL}, {how}, \
         waiting {wait}",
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
    let opts = messages::Options {
        cap: o.cap,
        when_full,
        always_writable: o.always_writable,
        sndbuf: o.sndbuf,
        show: o.show,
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
    echo::say(&format!(
        "listening on {at}{ports}, file descriptor {}, {KERNEL}, whole \
         messages with a 4-byte length; {queue}; asking for room to write \
         {ask}",
        fds.join(" and ")
    ));
    messages::serve_messages(listeners, opts).map_err(|e| e.to_string())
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
    // Chapter 5: the same line, with its length in front.
    let text = if o.framed {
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
    drop(held);
    if count.replied == o.phones {
        Ok(())
    } else {
        Err(format!("{} of {} phones replied", count.replied, o.phones))
    }
}
