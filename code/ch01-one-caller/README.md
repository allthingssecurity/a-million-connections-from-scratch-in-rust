# Chapter 1: One caller at a time

This folder holds chapter 1's scripts. The programs are in mela itself: `mela/src/echo.rs` (the echo server, one
phone at a time and a thread per phone, and the small client) and `mela/src/main.rs` (the `mela` command).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the sums in the chapter's "For the curious" boxes. Optional: `python3 ch01-one-caller/byhand.py` from
  the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch01-*.txt`. It is for the author and the
  verifiers; you do not need it.

Every step runs on your own Mac or Linux machine, from the `code` folder, with nothing but Rust and a terminal. Each
server listens on `127.0.0.1` port 2300, so nothing outside your machine can reach it. Ctrl-C stops a server. If the
server says `Address already in use`, another program holds port 2300: add the same `--port 2399` (or another free
port from 2300 to 2399) to every `echo`, `call` and `load` command, and use that port in place of 2300 with `nc`.
Chetan's tool and the desk end with a `mela: error: ...` line whenever a phone did not get its line back, as in step
7; that is the result the step is for.

```
# Step 1 (1.4): terminal 1, the echo server, one phone at a time
cargo run -q --release -- echo

# Step 2 (1.4): terminal 2, the desk sends Gudiya's announcement and gets it back
cargo run -q --release -- call

# Step 3 (1.5): terminal 2, a phone you type into; type a line and press Enter
nc 127.0.0.1 2300

# Step 4 (1.5): terminal 3, while terminal 2's nc is still open: a second phone
# Type a line and press Enter: nothing comes back until you stop the nc in
# terminal 2 with Ctrl-C.
nc 127.0.0.1 2300

# Step 5 (1.5): the same with timings. Terminal 2, the phone at ghat 3, holds
# the line for 3 s; start terminal 3, the desk, within those 3 s.
cargo run -q --release -- call --hold 3 "ghat 3, is anyone there?"
cargo run -q --release -- call

# Step 6 (1.5): while terminal 3 waits in step 5, terminal 4 lists what the
# server holds: its file descriptors and their addresses
lsof -nP -a -p "$(pgrep -f 'release/mela echo')" -i

# Step 7 (1.5): Chetan's tool, two phones, against the same server
cargo run -q --release -- load --phones 2

# Step 8 (1.6): terminal 1, stop the server (Ctrl-C) and start Karan's version
cargo run -q --release -- echo --threads
# then step 5 again, in terminals 2 and 3

# Step 9 (1.7): 1,000 and then 10,000 phones. Each program holds up to 10,000
# connections, more than a new Mac terminal allows (256 open files), so raise
# the limit in the terminal you run it from. ulimit -n changes only that
# terminal and the programs started from it; do the same in terminal 1 and
# start the server again from there.
ulimit -n 20000
cargo run -q --release -- load --phones 1000 --hold 4
cargo run -q --release -- load --phones 10000 --hold 4

# Step 10 (1.7): while step 9 holds its lines, in terminal 4: the server's
# threads, and its stacks (vmmap is the Mac's; on Linux the thread count is
# ps -o nlwp= -p "$(pgrep -f 'release/mela echo')", and there is no vmmap)
ps -M -p "$(pgrep -f 'release/mela echo')" | tail -n +2 | wc -l
vmmap -summary "$(pgrep -f 'release/mela echo')" | grep -E '^( +VIRTUAL|REGION TYPE|Stack)'

# Step 11 (1.8): the Mac's own limits on threads (Linux: cat /proc/sys/kernel/threads-max)
sysctl kern.num_taskthreads kern.num_threads
```

The 10,000-phone run of step 9 uses 10,000 port numbers on your machine's side. After it, wait about 30 seconds
before you run it again, or the next run finds fewer free ones.
