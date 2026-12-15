# Chapter 4: Only the lamps that are lit

This folder holds chapter 4's scripts. The programs are in mela itself: `mela/src/poller.rs` (one way to wait for lit
lines on both kernels), `mela/src/event_loop.rs` (the echo server on it: one thread, one wait, only the lit lines),
`mela/src/sys/kqueue.rs` and `mela/src/sys/epoll.rs` (mela's own calls to kqueue on the Mac and epoll on Linux, the
only new files allowed `unsafe` code), `mela/src/echo.rs` (the client, with `call --photo`, and Chetan's tool, with
`load --ports`) and `mela/src/main.rs` (the `mela` command).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the chapter's tiny examples. Optional: `python3 ch04-only-the-lit-lamps/byhand.py` from the `code`
  folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch04-*.txt` (the lab VM's in
  `results/raw/ch04-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 3 and 9 to 11 run on your Mac, from the `code` folder, on `127.0.0.1` port 2300. Steps 5 to 8 and 12 run
inside the lab VM, `mela-lab`, from `~/work/scale-book/code`, on `127.0.0.1` port 10000 (and 10001). Step 4 starts the
VM that "Before you start" made and copies the code into it, from the `scale-book` folder on the Mac. If a server
stops at once with `mela: error: 127.0.0.1:2300: Address already in use`, an earlier server is still running: stop it
with Ctrl-C, or give the server and its phones the same free port with `--port`. A `mela: error:` line at the end of a phone's run says how many of
its phones did not get their bytes back; in step 10 that is the expected result. Ctrl-C stops a server. Start the server first, then the
phones. A step that holds many phones needs a higher open-file limit in every terminal it uses: `ulimit -n 20000` on
the Mac, `ulimit -n 250000` in the VM; each changes only that terminal and the programs started from it.

On Linux without the lab VM (your own Linux machine, "Before you start", Choice B), skip step 4: build with
`cargo build -q --release` in your checkout's `code` folder, and run steps 5 to 8 and 12 from there. On an x86_64
machine, add `epoll_wait` to strace's list in steps 5 and 12.

```
# Step 1 (4.4): the kqueue server in slow motion: it prints every wake-up,
# the lit lines the kernel handed back, and what the loop did with them.
# Terminal 1:
cargo run -q --release -- echo --kqueue --show
# terminal 2, the phone at ghat 3 sends a line and holds for 2 s:
cargo run -q --release -- call --hold 2 "ghat 3, is anyone there?"
# terminal 3, within those 2 s, the desk:
cargo run -q --release -- call

# Step 2 (4.5): one phone talking among N. Terminal 1 (after ulimit -n 20000):
cargo run -q --release -- echo --kqueue
# terminal 2 (after ulimit -n 20000): Chetan's N - 1 silent phones, for
# N = 100, 1,000 and 10,000, one at a time
cargo run -q --release -- load --phones 99 --hold 14
cargo run -q --release -- load --phones 999 --hold 14
cargo run -q --release -- load --phones 9999 --hold 14
# terminal 3, while they hold: the desk sends 500 lines, one every 10 ms,
# and top counts the server's system calls
cargo run -q --release -- call --times 500 --every 10
top -l 3 -s 2 -pid "$(pgrep -f 'release/mela echo')" -stats pid,cpu,sysbsd,time,threads

# Step 3 (4.5): one wait, timed: a server whose kevent never waits, with N
# silent phones (N = 100, 1,000, 10,000), after ulimit -n 20000 in both
# terminals. Terminal 1:
cargo run -q --release -- echo --kqueue --wait 0
# terminal 2:
cargo run -q --release -- load --phones 1000 --hold 6

# Step 4 (4.6): on the Mac, from the scale-book folder: start the lab VM
# that Before you start made (sh code/lab/setup.sh vm, once)
sh code/lab/linux-box.sh start
# copy this checkout into the VM, as ~/work/scale-book, and build mela there
# (again after each git checkout: it copies afresh every time)
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'
# a shell inside the VM, in the code folder there
limactl shell mela-lab
cd ~/work/scale-book/code

# Step 5 (4.6): in the VM, the epoll server in slow motion, under strace,
# which prints each of its system calls. Terminal 1 (limactl shell mela-lab,
# then cd ~/work/scale-book/code):
strace -f -e trace=epoll_create1,epoll_ctl,epoll_pwait,accept4,recvfrom,sendto ../target/release/mela echo --epoll --port 10000 --show
# terminal 2 (another limactl shell mela-lab, cd ~/work/scale-book/code):
cargo run -q --release -- call --port 10000 --hold 2 "ghat 3, is anyone there?"
# terminal 3 (a third one), within those 2 s:
cargo run -q --release -- call --port 10000

# Step 6 (4.7): in the VM, one phone talking among N, up to 100,000.
# Terminal 1 (after ulimit -n 250000):
cargo run -q --release -- echo --epoll --port 10000
# terminal 2 (after ulimit -n 250000), N = 100, 1,000 and 10,000:
cargo run -q --release -- load --port 10000 --phones 9999 --hold 14
# terminal 3, while they hold:
cargo run -q --release -- call --port 10000 --times 500 --every 10
# For N = 100,000 the server listens on two ports, 10000 and 10001, and
# Chetan's tool shares its phones between them. Terminal 1:
cargo run -q --release -- echo --epoll --port 10000 --ports 2
# terminal 2:
cargo run -q --release -- load --port 10000 --ports 2 --phones 99999 --hold 14
# terminal 3, as above.

# Step 7 (4.7): in the VM, one wait, timed, with N silent phones. Terminal 1
# (after ulimit -n 250000; for N = 100,000 add --ports 2 to both):
cargo run -q --release -- echo --epoll --port 10000 --wait 0
# terminal 2:
cargo run -q --release -- load --port 10000 --phones 10000 --hold 6

# Step 8 (4.7): in the VM, chapter 3's poll server, the same way as steps 6
# and 7, for N = 100, 1,000 and 10,000: replace --epoll with --poll (and
# leave out --ports).
cargo run -q --release -- echo --poll --port 10000
cargo run -q --release -- echo --poll --port 10000 --wait 0

# Step 9 (4.8): on the Mac, the desk sends Gudiya's photo, 30,720 bytes, to
# the lamp (level-triggered). Terminal 1:
cargo run -q --release -- echo --kqueue --show
# terminal 2:
cargo run -q --release -- call --photo --hold 3

# Step 10 (4.9): the same photo to Karan's drop (edge-triggered, one read a
# wake-up). Terminal 1:
cargo run -q --release -- echo --kqueue --edge --show
# terminal 2; the desk waits 10 s for the photo, then holds 3 s, hangs up
# and ends with "mela: error: 4096 of 30720 bytes came back" (8192 in some
# runs on the Mac); the server then prints "Broken pipe" for that phone:
cargo run -q --release -- call --photo --hold 3
# terminal 3, while the desk holds: the bytes waiting in each socket of
# port 2300 (the Recv-Q column)
netstat -an -p tcp | grep -E '^Proto|[.]2300 .*ESTABLISHED'

# Step 11 (4.9): Aditi's fix: read until "not now". Terminal 1:
cargo run -q --release -- echo --kqueue --edge --drain --show
# terminal 2:
cargo run -q --release -- call --photo --hold 3

# Step 12 (4.9): steps 9 to 11 in the VM, with --epoll --port 10000 in
# terminal 1 and --port 10000 in terminal 2; Karan's under strace:
strace -f -e trace=epoll_ctl,epoll_pwait,accept4,recvfrom,sendto ../target/release/mela echo --epoll --port 10000 --edge --show
# terminal 3, while the desk holds:
ss -tn state established '( sport = :10000 or dport = :10000 )'

# Step 13: on the Mac, when you are done for the day, stop the VM (it holds
# 16 GiB of the Mac's memory while it runs; `sh code/lab/linux-box.sh start`
# from the scale-book folder starts it again)
sh code/lab/linux-box.sh stop
```

After a run with thousands of phones on the Mac, wait about 30 seconds before the next one: the Mac keeps each hung-up
line's port number busy for that long.
