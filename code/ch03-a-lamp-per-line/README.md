# Chapter 3: A lamp per line

This folder holds chapter 3's scripts. The programs are in mela itself: `mela/src/readiness.rs` (one thread that
waits for the kernel to say which phones have something to read: Karan's `select` server and the `poll` server),
`mela/src/sys/` (mela's own calls to the kernel through `libc`: `poll.rs`, `select.rs` and `cpu.rs`, the only files
allowed `unsafe` code), `mela/src/echo.rs` (the client, with `call --every`) and `mela/src/main.rs` (the `mela`
command).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the tiny examples and the sums in the chapter's "For the curious" boxes. Optional: `python3
  ch03-a-lamp-per-line/byhand.py` from the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch03-*.txt`. It is for the author and the
  verifiers; you do not need it.

Every step runs on your own Mac or Linux machine, from the `code` folder, with nothing but Rust and a terminal. Each
server listens on `127.0.0.1` port 2300. Ctrl-C stops a server. Start the server first, then the phones. If a server
says `Address already in use`, an earlier server still holds port 2300: stop it with Ctrl-C, or add the same `--port
2399` (or another free port from 2300 to 2399) to every `echo`, `call` and `load` command. A run that ends with a `mela:
error: ...` line is telling you how many phones did not get their bytes back; the chapter says when that is the expected
result. Steps that hold many phones need a higher open-file limit in every terminal you use: `ulimit -n 20000` changes
only that terminal and the programs started from it.

```
# Step 1 (3.7): terminal 1, chapter 2's loop with nobody calling, then
# (Ctrl-C) the poll loop with nobody calling; watch the CPU in the report
# lines for a few seconds each
cargo run -q --release -- echo --ask
cargo run -q --release -- echo --poll

# Step 2 (3.4): Karan's select server, and 2,000 phones. Terminal 1:
ulimit -n 20000
cargo run -q --release -- echo --select
# terminal 2:
ulimit -n 20000
cargo run -q --release -- load --phones 2000 --hold 3

# Step 3 (3.4): Karan's bigger set. Terminal 1, after Ctrl-C:
cargo run -q --release -- echo --select --set-bits 2048
# then in terminal 2, after about 30 seconds, the same load as in step 2

# Step 4 (3.6): terminal 1, the poll server in slow motion: it prints every
# poll call and what it found
cargo run -q --release -- echo --poll --show
# terminal 2, the phone at ghat 3 sends a line and holds for 2 s:
cargo run -q --release -- call --hold 2 "ghat 3, is anyone there?"
# terminal 3, within those 2 s, the desk:
cargo run -q --release -- call

# Step 5 (3.8): one phone talking among N. Terminal 1, the poll server
# (after ulimit -n 20000):
cargo run -q --release -- echo --poll
# terminal 2 (after ulimit -n 20000): Chetan's N - 1 silent phones, for
# N = 100, 1,000 and 10,000, one at a time
cargo run -q --release -- load --phones 99 --hold 14
cargo run -q --release -- load --phones 999 --hold 14
cargo run -q --release -- load --phones 9999 --hold 14
# terminal 3, while they hold: the desk sends 500 lines, one every 10 ms,
# and top counts the server's system calls (macOS top; on Linux, top -p PID
# shows the CPU share)
cargo run -q --release -- call --times 500 --every 10
top -l 3 -s 2 -pid "$(pgrep -f 'release/mela echo')" -stats pid,cpu,sysbsd,time,threads

# Step 6 (3.8): one poll call, timed: a server whose poll never waits, with
# N silent phones (N = 100, 1,000, 10,000), after ulimit -n 20000 in both
# terminals. Terminal 1:
cargo run -q --release -- echo --poll --wait 0
# terminal 2:
cargo run -q --release -- load --phones 1000 --hold 6
```

After a run with thousands of phones, wait about 30 seconds before the next one: the Mac keeps each hung-up line's
port number busy for that long.
