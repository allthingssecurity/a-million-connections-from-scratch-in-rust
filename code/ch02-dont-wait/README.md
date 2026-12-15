# Chapter 2: Don't wait

This folder holds chapter 2's scripts. The programs are in mela itself: `mela/src/nonblocking.rs` (one thread that
asks every phone in turn, Karan's sleep, and the slow-motion `--show`), `mela/src/echo.rs` (the client, with `call
--times`) and `mela/src/main.rs` (the `mela` command).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the sums in the chapter's "For the curious" boxes. Optional: `python3 ch02-dont-wait/byhand.py` from
  the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch02-*.txt`. It is for the author and the
  verifiers; you do not need it.

Every step runs on your own Mac or Linux machine, from the `code` folder, with nothing but Rust and a terminal. Each
server listens on `127.0.0.1` port 2300. Ctrl-C stops a server. Start the server first, then the phones. If a server
says `Address already in use`, an earlier server still holds port 2300: stop it with Ctrl-C, or add the same `--port
2399` (or another free port from 2300 to 2399) to every `echo`, `call` and `load` command. A run that ends with a `mela:
error: ...` line is telling you how many phones did not get their bytes back; the chapter says when that is the expected
result.

```
# Step 1 (2.2): terminal 1, the server: one thread asking every phone in turn
cargo run -q --release -- echo --ask

# Step 2 (2.2): terminal 2, the phone at ghat 3 sends a line and holds for 2 s
cargo run -q --release -- call --hold 2 "ghat 3, is anyone there?"

# Step 3 (2.2): terminal 3, within those 2 s: the server's sockets and their
# file flags (NB: non-blocking), and its threads. On Linux, lsof +fg prints
# the same column; count threads with ps -o nlwp= -p PID.
lsof +fg -nP -a -p "$(pgrep -f 'release/mela echo')" -i
ps -M -p "$(pgrep -f 'release/mela echo')"

# Step 4 (2.3): terminal 1, stop the server (Ctrl-C) and start it in slow
# motion: it prints every call it makes
cargo run -q --release -- echo --ask --show
# then in terminal 2 step 2 again, and within its 2 s, in terminal 3, the desk:
cargo run -q --release -- call

# Step 5 (2.4): Chetan's tool. Each program holds up to 10,000 connections,
# so raise the open-file limit in every terminal you use (ulimit -n changes
# only that terminal and the programs started from it). Terminal 1:
ulimit -n 20000
cargo run -q --release -- echo --ask
# terminal 2:
ulimit -n 20000
cargo run -q --release -- load --phones 1000 --hold 12
cargo run -q --release -- load --phones 10000 --hold 12

# Step 6 (2.5): while step 5 holds its lines, terminal 3: the desk sends 100
# more lines, and top counts the server's CPU and system calls (macOS top;
# on Linux, top -p PID shows the CPU share)
cargo run -q --release -- call --times 100
top -l 3 -s 2 -pid "$(pgrep -f 'release/mela echo')" -stats pid,cpu,sysbsd,time,threads

# Step 7 (2.5): nobody calling at all: start the server alone and watch its
# report lines for a few seconds
cargo run -q --release -- echo --ask

# Step 8 (2.6): Karan's sleep, 1 ms and then 10 ms, with steps 5 and 6 at
# 1,000 phones each time
cargo run -q --release -- echo --ask --sleep 1
cargo run -q --release -- echo --ask --sleep 10
```

The 10,000-phone run of step 5 uses 10,000 port numbers on your machine's side. After it, wait about 30 seconds
before you run it again, or the next run finds fewer free ones.
