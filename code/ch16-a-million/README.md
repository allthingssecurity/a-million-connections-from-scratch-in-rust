# Chapter 16: A million

This folder holds chapter 16's scripts. The programs are in mela itself: `mela/src/limits.rs` and
`mela/src/sys/limits.rs` (`mela limits`: the limits a million lines meet, read from the kernel, on Linux and on the
Mac, with no administrator), `mela --backlog N` (asks the kernel for a listen queue of N calls, chapter 10's
`waiting_room`, for `echo --epoll` and `echo --kqueue`), and the tools' new options: `--from-ips N` for the database
tool (`mela/src/pgload.rs`, as chapter 10 gave it to `fanout` and chapter 13 to `load --echo`) and `--warm SECONDS`
(counts only the answers after the first SECONDS of a busy run), the server's CPU while every phone is quiet and the
tool's own memory (`mela/src/echoload.rs`), and the time to each lakh of phones in `fanout`.

The limits themselves are raised by `code/lab/million-limits.sh`, inside the lab VM or on your own Linux machine,
never on the Mac:

- `sudo sh lab/million-limits.sh show`: what the machine has now;
- `sudo sh lab/million-limits.sh ubuntu`: Ubuntu's own port range and listen queues, to meet each limit as the chapter
  does (the lab VM has had raised ones since chapter 0). It leaves the open files alone: chapter 0's file gives every
  login of the lab VM 2,100,000, so step 2 lowers them in the shell with `ulimit`;
- `sudo sh lab/million-limits.sh apply [files] [ports] [queue]`: raise them, now and after a restart;
- `sudo sh lab/million-limits.sh undo`: put back what the machine had before the first `ubuntu` or `apply` (in the lab
  VM, chapter 0's raised values) and delete this script's own two files; chapter 0's files stay.

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch16-a-million/byhand.py` from the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch16-*.txt` (the lab VM's in
  `results/raw/ch16-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Step 1 runs on your Mac, from the `code` folder. Steps 2 to 8 run inside the lab VM, `mela-lab` (start it with `sh
lab/linux-box.sh start` and open a shell with `sh lab/linux-box.sh shell`), from `~/work/scale-book/code`; servers
listen on 127.0.0.1, port 10000. Ctrl-C stops a server. Start the server first, then the phones. Every run with a
million lines takes about 8 GiB of the VM's memory for the kernel alone (both ends of every line), and `free -g`
should show at least 12 GiB available before you start one.

Open files: `ulimit` and `sudo prlimit ... --pid $$` change only the terminal they are typed in, and the programs
started from it. From step 4 on, both terminals, the server's and the phones', need the `prlimit` line; each keeps
2,100,000 until it is closed, and a new terminal needs the line again.

On Linux without the lab VM (your own Linux machine, Choice B), every step runs as written. Run `sudo sh
lab/million-limits.sh undo` when you are done: it puts back your own values.

```
# Step 1 (16.1): the Mac's limits (no sudo; the Mac stays at 10,000 lines)
ulimit -n 30000
cargo run -q --release -- limits

# Step 2 (16.1): the VM's limits, Ubuntu's own (terminal 1, in the VM). The
# two ulimit lines give this terminal a new Ubuntu login's 1,024 and
# 524,288 open files, the soft one first:
sudo sh lab/million-limits.sh ubuntu
ulimit -Sn 1024
ulimit -Hn 524288
cargo run -q --release -- limits

# Step 3 (16.2): open files. Terminal 1, as step 2 left it:
cargo run -q --release -- echo --epoll --port 10000
# terminal 2, at 1024 too (ulimit -Sn 1024), then at 524288 (ulimit -n 524288):
cargo run -q --release -- load --echo --port 10000 --phones 2000 --threads 4 --quiet 1

# Step 4 (16.3 and 16.4): ports, then the hard limit. Both terminals:
ulimit -n 524288
# terminal 1: the server as in step 3. Terminal 2: the phones from one
# address, from 64, then 600,000 (the tool stops at its hard limit):
cargo run -q --release -- load --echo --port 10000 --phones 100000 --threads 4 --quiet 1
cargo run -q --release -- load --echo --port 10000 --phones 100000 --from-ips 64 --threads 4 --quiet 1
cargo run -q --release -- load --echo --port 10000 --phones 600000 --from-ips 64 --threads 4 --quiet 1
# raise it, as root, in BOTH terminals (Ctrl-C the server first):
sudo prlimit --nofile=2100000:2100000 --pid $$
# terminal 1, the server again:
cargo run -q --release -- echo --epoll --port 10000
# terminal 2: the 600,000 again (all connect); a million with Ubuntu's port
# range (Ctrl-C after a minute); the wider range, and the million again:
cargo run -q --release -- load --echo --port 10000 --phones 600000 --from-ips 64 --threads 4 --quiet 1
cargo run -q --release -- load --echo --port 10000 --phones 1000000 --from-ips 64 --threads 4 --quiet 5
sudo sh lab/million-limits.sh apply ports
cargo run -q --release -- load --echo --port 10000 --phones 1000000 --from-ips 64 --threads 4 --quiet 5

# Step 5 (16.5): the listen queue. Terminal 1 (step 4's, with its prlimit), one at a time:
cargo run -q --release -- echo --epoll --port 10000
cargo run -q --release -- echo --epoll --port 10000 --backlog 65535
# terminal 2, every phone calling at once (--pace 0):
cargo run -q --release -- load --echo --port 10000 --phones 1000000 --from-ips 64 --threads 4 --pace 0 --quiet 1
# then raise the kernel's cap and run the second server again:
sudo sh lab/million-limits.sh apply queue

# Step 6 (16.6): the million, held. Terminal 1 (step 4's, with its prlimit):
cargo run -q --release -- echo --epoll --port 10000 --backlog 65535
# terminal 2 (PID: the server's, from pgrep -f 'mela echo'):
cargo run -q --release -- load --echo --port 10000 --phones 1000000 --from-ips 64 --threads 4 --quiet 20 --watch PID
# terminal 3, while the lines are up: the kernel's memory
grep -E 'MemAvailable|^Slab' /proc/meminfo; ss -s; cat /proc/net/sockstat

# Step 7 (16.7 and 16.8): every runtime at a million, one at a time, and the photo to a
# million subscribers (chapter 10's broker; terminals 1 and 2 as in step 6):
RUNS=1 ONLY=runtimes sh ch16-a-million/run.sh vm
cargo run -q --release -- broker --port 10000
cargo run -q --release -- fanout --port 10000 --phones 1000000 --readers 4 --from-ips 64 --times 3

# Step 8 (16.10 to 16.12): the database with a million lines. Terminal 1 (with its prlimit):
taskset -c 0-3 cargo run -q --release -- db --port 10000 --shards 4 --dir ch16-a-million/data
# terminal 2: every 30 s, every 10 s, every second; then all at once
taskset -c 4-7 cargo run -q --release -- load --db --port 10000 --phones 1000000 --from-ips 64 --threads 4 --every 30000 --for 30
taskset -c 4-7 cargo run -q --release -- load --db --port 10000 --phones 1000000 --from-ips 64 --threads 4 --every 10000 --for 30
taskset -c 4-7 cargo run -q --release -- load --db --port 10000 --phones 1000000 --from-ips 64 --threads 4 --every 1000 --for 20
taskset -c 4-7 cargo run -q --release -- load --db --port 10000 --phones 1000000 --from-ips 64 --threads 4 --busy 1000000 --for 60 --warm 30
# delete the data after each run: rm -rf ch16-a-million/data

# Done: put back the limits the VM had before
sudo sh lab/million-limits.sh undo
```
