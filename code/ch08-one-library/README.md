# Chapter 8: One library, two kernels

This folder holds chapter 8's scripts. The programs are in mela itself: `mela/src/runtime.rs` (mela's loop as a
library: one `Loop` over kqueue and epoll, with chapter 6's timers and chapter 7's back room behind it, which calls
back the functions it is handed), `mela/src/executor.rs` (futures on top of it: the bridge from a callback to a
future, the waits a task can make, a line and a listening socket that wait with futures, and the executor with its
queue of tasks and their wakers), `mela/src/desk.rs` (the desk written on the library twice: Karan's callbacks and
Aditi's tasks), `mela/src/poller.rs`, `mela/src/sys/kqueue.rs` and `mela/src/sys/epoll.rs` (a line put on the
kernel's list for reading and writing at once, edge-triggered) and `mela/src/main.rs` (the `mela` command: `mela
desk`, with `--async`, `--register`, `--no-sync`, `--workers` and `--show`). The referee is in
`referees/mio-echo/`: an echo server on mio 1.2.6, the library under Tokio, in a workspace of its own.

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch08-one-library/byhand.py` from the `code` folder; `--answers` adds the answers to "Your
  turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch08-*.txt` (the lab VM's in
  `results/raw/ch08-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 5 run on your Mac, from the `code` folder, on `127.0.0.1` port 2300. Steps 6 to 8 run inside the lab VM,
`mela-lab`, from `~/work/scale-book/code`, on `127.0.0.1` port 10000. Ctrl-C stops a server. Start the server first,
then the phones. Steps that pass `--register register.txt` write that file in the `code` folder; delete it
afterwards. Step 4 builds the referee, which downloads mio 1.2.6 (and `libc`, `log`) the first time.

On Linux without the lab VM (your own Linux machine), every step runs exactly as written: `mela desk` has no
`--kqueue` or `--epoll`. Use port 10000 as the VM does if you like, and `strace` in place of `sample`.

```
# Step 1 (8.1): which files name a kernel (how many lines in each; the
# pattern also finds cfg(not(target_os = ...))), then each file's length
grep -c -E 'cfg\((not\()?target_os' mela/src/*.rs mela/src/sys/*.rs
wc -l mela/src/*.rs mela/src/sys/*.rs

# Step 2 (8.2 and 8.6): one phone in slow motion, Karan's callbacks and
# then Aditi's tasks. Terminal 1, one of:
cargo run -q --release -- desk --register register.txt --show
cargo run -q --release -- desk --async --register register.txt --show
# terminal 2:
cargo run -q --release -- call --framed

# Step 3 (8.8 and 8.9): Chetan's crowd, 1,000 and then 10,000 phones that
# send again as soon as their receipt is back, 5 s, against each desk
# (the register not synced). Wait about 35 s after a crowd of 10,000
# before the next one (chapter 4). Terminal 1, one of:
cargo run -q --release -- desk --register register.txt --no-sync
cargo run -q --release -- desk --async --register register.txt --no-sync
# terminal 2 (for 10,000 phones, run `ulimit -n 20000` in both terminals
# first):
cargo run -q --release -- crowd --phones 1000 --for 5
cargo run -q --release -- crowd --phones 10000 --for 5

# Step 4 (8.10): the referee: mio's loop against mela's, the same crowd.
# Build it once:
(cd referees/mio-echo && cargo build -q --release)
# terminal 1, one of:
../target/release/mio-echo 2300
cargo run -q --release -- desk
cargo run -q --release -- desk --async
# terminal 2:
cargo run -q --release -- crowd --phones 1000 --for 5

# Step 5 (8.10): where each server's thread waits: sample(1) for 2 s
# while 100 phones talk (no administrator rights needed). Terminal 1,
# mio-echo or mela desk --async as in step 4; terminal 2:
cargo run -q --release -- crowd --phones 100 --for 4
# terminal 3, at once, the server's own process (not Chetan's crowd,
# which is a mela too), one of:
sample $(pgrep -x mio-echo) 2
sample $(pgrep -f 'mela desk') 2

# Step 6 (8.3): on the Mac, from the scale-book folder, with ch08 checked
# out: start the lab VM, copy this checkout into it, as
# ~/work/scale-book, and build mela and the referee there
sh code/lab/linux-box.sh start
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release && (cd referees/mio-echo && cargo build -q --release)'
# then, in the VM (limactl shell mela-lab, then cd ~/work/scale-book/code),
# steps 2 to 4 with --port 10000 on every command: the same mela desk,
# now on epoll

# Step 7 (8.10): the calls each server makes to epoll, for one phone,
# under strace. Terminal 1, one of:
strace -f -e trace=epoll_create1,epoll_ctl,epoll_pwait,eventfd2,accept4 ../target/release/mio-echo 10000
strace -f -e trace=epoll_create1,epoll_ctl,epoll_pwait,eventfd2,accept4 ../target/release/mela desk --async --port 10000
# terminal 2:
cargo run -q --release -- call --port 10000 --framed
# and every call while 100 phones talk for 3 s: terminal 1, one of:
strace -f -c -S calls ../target/release/mio-echo 10000
strace -f -c -S calls ../target/release/mela desk --async --port 10000
# terminal 2, then Ctrl-C in terminal 1 for strace's table:
cargo run -q --release -- crowd --port 10000 --phones 100 --for 3

# Step 8 (8.9): 100,000 quiet phones in the VM, on two ports (chapter 4),
# each desk. In both terminals first: ulimit -n 250000. Terminal 1, one of:
cargo run -q --release -- desk --port 10000 --ports 2 --register register.txt --no-sync
cargo run -q --release -- desk --async --port 10000 --ports 2 --register register.txt --no-sync
# terminal 2:
cargo run -q --release -- load --port 10000 --ports 2 --framed --phones 100000 --hold 3
# Only when you are done with the VM for today (chapter 9 uses it again;
# leave it running if you go on):
sh code/lab/linux-box.sh stop
```

Every step's output is saved in `results/raw/`: step 1 in `ch08-cfg.txt`, step 2 in `ch08-slow-callbacks.txt` and
`ch08-slow-async.txt`, the desks' first lines in `ch08-sizes.txt`, step 3 in `ch08-crowd.txt`, step 4 in
`ch08-referee.txt`, step 5 in `ch08-sample.txt`, the VM's steps 2 to 4 in `ch08-vm-slow-callbacks.txt`,
`ch08-vm-slow-async.txt`, `ch08-vm-sizes.txt`, `ch08-vm-crowd.txt` and `ch08-vm-referee.txt`, step 7 in
`ch08-vm-trace.txt`, and step 8 (with 1,000 and 10,000 quiet phones too) in `ch08-vm-hold.txt`.
