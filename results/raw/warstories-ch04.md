# War stories, chapter 4

## 1. A field that cannot be borrowed

What happened: the first build of `sys/kqueue.rs`'s tests failed with `error[E0793]: reference to field of packed
struct is unaligned` on `assert_eq!(ev[0].data, 6)`.

Cause: the `libc` crate 0.2.191 declares the Mac's `struct kevent` `#[repr(packed(4))]`; `assert_eq!` takes a
reference to its arguments, and Rust refuses a reference to a field that may not be aligned.

Fix: copy the fields first, `let (fd, data) = (ev[0].ident, ev[0].data);`, in the test and in `poller.rs`. The
chapter has a "For the curious" box on it (section 4.2).

## 2. strace kept the server alive

What happened: the first pass of `run.sh vm` stopped for three minutes after the slow-motion run, with its traced
server still running in the VM.

Cause: the server was started as `strace ... mela echo`, so `$!` was strace's process. `kill` of strace detached it
from mela and left mela running; `wait` on strace never returned while its child lived.

Fix: `stop_server` kills strace's child (`pgrep -P "$SERVER" mela`) first, then strace, which then ends by itself.
The traced runs' last strace lines show the server's own `--- SIGTERM ---`.

## 3. The drop falls again when the caller hangs up

What happened: in a first try of Karan's edge-triggered server on the Mac, the desk gave up after 10 s and hung up;
the server then woke (wake-up 3, "26624 bytes waiting"), read and wrote 4,096 more bytes, and then hung up on the
desk with "Broken pipe".

Cause: the desk's hang-up is a change on the socket, so the drop falls once more. By then the desk had closed its
end, and the server's write failed.

Consequence: the hang lasts exactly as long as the caller is patient. `run.sh` stops the server before the desk hangs
up, so the results show the hang and nothing after it (`results/raw/ch04-photo-karan.txt`). mela's `serve` now
returns `Heard::Broken` with the error, and `--show` prints it, so a failed write no longer looks like a hang-up.

## 4. The open-file limit and Lima's shared connection

What happened: right after `sh code/lab/setup.sh vm`, whose last lines say "open files 2100000 ... (new logins:
2100000)", a new `limactl shell mela-lab` showed `ulimit -n` 1024 and `ulimit -Hn` 524288.

Cause: Lima keeps one SSH connection into the VM open and reuses it for every `limactl shell`, so a new shell is not a
new login, and the new `/etc/security/limits.d/90-mela-lab.conf` is not read.

Fix: none needed for chapter 4 (`ulimit -n 250000` is under 524,288). After `sh code/lab/linux-box.sh stop` and
`start` (7 s), new shells showed 2100000 (`results/raw/ch04-vm-setup.txt`). Reported to the lead for the lab notes.

## 5. Lima and the Mac's login name

What happened: `limactl create` printed a warning that the Mac's login name "is not a valid Linux username (must match
`^[a-z_][a-z0-9_-]*$`); using `lima` instead". Inside the VM the user is `lima`.

Consequence: harmless; the chapter says so in one sentence. The results files never name the home folder.

## 6. Connecting 10,000 phones

Not a failure, a number nobody asked for: Chetan's 9,999 phones took a median 24.573 s to connect to chapter 3's poll
server and 1.282 s to the kqueue server on the same Mac (`results/raw/ch03-rate-10000.txt`,
`results/raw/ch04-kqueue-rate-10000.txt`). Each `accept` is a wake-up too, and with poll every one of them walked
the whole, growing list. The chapter keeps it as one row of section 4.5's table.
