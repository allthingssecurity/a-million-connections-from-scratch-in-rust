# Chapter 6: The alarm clock on the desk

This folder holds chapter 6's scripts. The programs are in mela itself: `mela/src/timer.rs` (the loop's monotonic
clock, and the three structures that keep timers: Karan's sorted list, a binary heap and a hierarchical timing wheel,
with `mela timers`' measurement), `mela/src/messages.rs` (the event loop for whole messages, now with a quiet timer
per phone, the wait that lasts until the nearest timer, the desk's retry timer and the register on disk) and
`mela/src/main.rs` (the `mela` command: `echo --idle`, `--timers`, `--register`, `call --retry`, `mela timers` and
`mela clocks`).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the chapter's tiny examples. Optional: `python3 ch06-the-alarm-clock/byhand.py` from the `code`
  folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch06-*.txt` (the lab VM's in
  `results/raw/ch06-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 9 run on your Mac, from the `code` folder, on `127.0.0.1` port 2300. Steps 10 and 11 run inside the lab VM,
`mela-lab`, from `~/work/scale-book/code`, on `127.0.0.1` port 10000. Ctrl-C stops a server. Start the server first,
then the phones. Steps 1 and 6 hold up to 10,000 phones and need a higher open-file limit in both their terminals:
`ulimit -n 30000`, which changes only that terminal and the programs started from it.

On Linux without the lab VM (your own Linux machine), every step runs the same with `--epoll` in place of `--kqueue`.

```
# Step 1 (opening): chapter 5's server and 999 phones that say one line
# and then nothing. Terminal 1:
cargo run -q --release -- echo --kqueue --messages
# terminal 2 (after ulimit -n 30000):
cargo run -q --release -- load --framed --phones 999 --hold 20

# Step 2 (6.2): a quiet timer of 10 s for every phone, kept in Karan's
# sorted list, and two phones that say one line each, 3 s apart, then
# nothing. Terminal 1:
cargo run -q --release -- echo --kqueue --messages --idle 10 --timers list --show
# terminal 2, and 3 s later terminal 3:
cargo run -q --release -- call --framed --hold 15

# Step 3 (6.3): a quiet timer of 5 s, and the desk, which sends a line
# every 2 s for 10 s and then holds the line without a word. Terminal 1:
cargo run -q --release -- echo --kqueue --messages --idle 5 --timers list --show
# terminal 2:
cargo run -q --release -- call --framed --times 5 --every 2000 --hold 8

# Step 4 (6.4 to 6.7): Chetan's measurement of the three structures, one
# run each, at 10,000, 100,000 and 1,000,000 timers (the list at a
# million takes about 4 s)
for kind in list heap wheel; do
  for n in 10000 100000 1000000; do
    cargo run -q --release -- timers --timers $kind --held $n --ops 10000
  done
done

# Step 5 (6.9): mela 0.6.0 as it is now: the wheel, one silent phone in
# slow motion. Terminal 1:
cargo run -q --release -- echo --kqueue --messages --idle 10 --show
# terminal 2:
cargo run -q --release -- call --framed --hold 12

# Step 6 (6.9): 9,999 silent phones, each hung up on after 10 s. Terminal 1
# (after ulimit -n 30000):
cargo run -q --release -- echo --kqueue --messages --idle 10
# terminal 2 (after ulimit -n 30000):
cargo run -q --release -- load --framed --phones 9999 --hold 15

# Step 7 (6.9): chapter 5's slow phone, now one that stops reading: a cap,
# and a quiet timer of 5 s. Terminal 1:
cargo run -q --release -- echo --kqueue --messages --cap 65536 --idle 5 --show
# terminal 2:
cargo run -q --release -- weak --gap 10 --read 4096 --read-gap 20000 --for 12

# Step 8 (6.10): the desk's retry timer. Terminal 1:
cargo run -q --release -- echo --kqueue --messages
# terminal 2, once with the server answering:
cargo run -q --release -- call --framed --retry 500
# then pause the server (Ctrl-Z in terminal 1), run the same command in
# terminal 2, and within 2 s resume the server (fg in terminal 1)

# Step 9 (6.11): the desk's register on disk, written from inside the
# loop. Terminal 1, one of:
cargo run -q --release -- echo --kqueue --messages
cargo run -q --release -- echo --kqueue --messages --register register.txt
# terminal 2:
cargo run -q --release -- call --framed --times 200 --every 10

# Step 10 (6.2): on the Mac, from the scale-book folder, with ch06
# checked out: start the lab VM, then copy this checkout into it, as
# ~/work/scale-book, and build mela there (chapter 4, step 4)
sh code/lab/linux-box.sh start
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'
# then, in the VM, the slow motion of step 2 with epoll, under strace.
# Terminal 1 (limactl shell mela-lab, then cd ~/work/scale-book/code):
strace -f -tt -e trace=epoll_pwait,accept4,recvfrom,sendto ../target/release/mela echo --epoll --port 10000 --messages --idle 10 --timers list --show
# terminal 2, and 3 s later terminal 3 (each another limactl shell
# mela-lab, cd ~/work/scale-book/code):
cargo run -q --release -- call --port 10000 --framed --hold 15
# steps 4 to 6 run the same in the VM with --epoll --port 10000

# Step 11 (6.8): the two clocks, in the VM. Terminal 1:
cargo run -q --release -- clocks --for 8
# terminal 2, about 2 s later: set the VM's clock back 120 s, and about
# 3 s after that, forward again (sudo: the VM's own clock, never the
# Mac's; on a Linux machine of your own, only if nothing on it minds
# its clock jumping)
sudo date -s "@$(( $(date +%s) - 120 ))"
sudo date -s "@$(( $(date +%s) + 120 ))"
```

Every step's output is saved in `results/raw/`: step 1 in `ch06-wall.txt`, step 2 in `ch06-nearest.txt`, step 3 in
`ch06-reset.txt`, step 4 in `ch06-timers.txt`, step 5 in `ch06-wheel.txt`, step 6 in `ch06-idle-10000.txt`, step 7
in `ch06-stopped.txt`, step 8 in `ch06-retry.txt` (`run.sh` pauses the server with `kill -STOP` and resumes it with
`kill -CONT`), step 9 in `ch06-register.txt`, step 10 in `ch06-vm-nearest.txt` (and the VM's 9,999 silent phones in
`ch06-vm-idle-10000.txt`), and step 11 in `ch06-vm-clocks.txt`.
