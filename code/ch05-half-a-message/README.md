# Chapter 5: Half a message

This folder holds chapter 5's scripts. The programs are in mela itself: `mela/src/buffer.rs` (the input buffer, which
keeps the pieces of a message until all of it is in, and the write queue, which keeps the part of a reply the kernel
has not taken), `mela/src/messages.rs` (the event loop for whole messages, and `mela weak`, Chetan's phone on the weak
network), `mela/src/sys/sockopt.rs` (setting the kernel's room for a socket's bytes), `mela/src/sys/memory.rs` (the
server's own memory, read from the kernel), `mela/src/poller.rs` with `sys/kqueue.rs` and `sys/epoll.rs` (now also
watching for room to write, and changing what a line is watched for) and `mela/src/main.rs` (the `mela` command).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the chapter's tiny examples. Optional: `python3 ch05-half-a-message/byhand.py` from the `code`
  folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch05-*.txt` (the lab VM's in
  `results/raw/ch05-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 6 run on your Mac, from the `code` folder, on `127.0.0.1` port 2300. Step 7 runs inside the lab VM,
`mela-lab`, from `~/work/scale-book/code`, on `127.0.0.1` port 10000. Ctrl-C stops a server. Start
the server first, then the phones. Step 4 holds 1,000 phones and needs a higher open-file limit in both its terminals:
`ulimit -n 20000`, which changes only that terminal and the programs started from it.

On Linux without the lab VM (your own Linux machine), every step runs the same with `--epoll` in place of `--kqueue`.

```
# Step 1 (5.1): chapter 4's server and the phone at ghat 9. Terminal 1:
cargo run -q --release -- echo --kqueue --show
# terminal 2: Gudiya's announcement and her photo, each with its length in
# front, sent in pieces of 10,000 bytes, 50 ms apart
cargo run -q --release -- weak
# then, with chapter 4's server started again without --show, the slow
# phone: a photo every 10 ms, the replies read 4,096 bytes every 20 ms,
# for 6 s
cargo run -q --release -- weak --gap 10 --read 4096 --read-gap 20 --for 6

# Step 2 (5.2, 5.3): the input buffer's tests, a message split across
# three reads among them
cargo test -q buffer

# Step 3 (5.3, 5.4): the server for whole messages in slow motion, with the
# kernel's room for each phone's replies made 8,192 bytes. Terminal 1:
cargo run -q --release -- echo --kqueue --messages --sndbuf 8192 --show
# terminal 2:
cargo run -q --release -- weak

# Step 4 (5.5): asking for room to write only while the queue is not empty,
# against asking all the time. Terminal 1 (after ulimit -n 20000), one of:
cargo run -q --release -- echo --kqueue --messages
cargo run -q --release -- echo --kqueue --messages --always-writable
# terminal 2 (after ulimit -n 20000): Chetan's 999 silent phones
cargo run -q --release -- load --framed --phones 999 --hold 12
# terminal 3, after 2 s: the desk sends 500 lines, one every 10 ms
cargo run -q --release -- call --framed --times 500 --every 10

# Step 5 (5.6): Karan's queue with no cap, and the slow phone. Terminal 1:
cargo run -q --release -- echo --kqueue --messages
# terminal 2:
cargo run -q --release -- weak --gap 10 --read 4096 --read-gap 20 --for 10
# terminal 3, at about 5 s: the bytes the kernel holds for both ends
netstat -an -p tcp | grep -E '^Proto|[.]2300 .*ESTABLISHED'

# Step 6 (5.7): a cap of 65,536 bytes a phone; then stop reading from it,
# or hang up on it. Terminal 1, one of:
cargo run -q --release -- echo --kqueue --messages --cap 65536
cargo run -q --release -- echo --kqueue --messages --cap 65536 --when-full drop
# terminal 2, and terminal 3 as in step 5:
cargo run -q --release -- weak --gap 10 --read 4096 --read-gap 20 --for 10

# Step 7 (5.8): on the Mac, from the scale-book folder, with ch05 checked
# out: start the lab VM, then copy this checkout into it, as
# ~/work/scale-book, and build mela there (chapter 4, step 4)
sh code/lab/linux-box.sh start
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'
# then, in the VM, the slow-motion run of step 3 with epoll, under strace.
# Terminal 1 (limactl shell mela-lab, then cd ~/work/scale-book/code):
strace -f -e trace=epoll_ctl,epoll_pwait,accept4,recvfrom,sendto,setsockopt,getsockopt ../target/release/mela echo --epoll --port 10000 --messages --sndbuf 8192 --show
# terminal 2 (another limactl shell mela-lab, cd ~/work/scale-book/code):
cargo run -q --release -- weak --port 10000
# then the slow phone against the capped server, under strace, for 3 s
# (section 5.8's second trace). Terminal 1:
strace -f -e trace=epoll_ctl,sendto ../target/release/mela echo --epoll --port 10000 --messages --cap 65536
# terminal 2:
cargo run -q --release -- weak --port 10000 --gap 10 --read 4096 --read-gap 20 --for 3
# steps 4 to 6 run the same in the VM with --epoll --port 10000 (and
# ss -tn state established in place of netstat)
```

Every step's output is saved in `results/raw/`: step 1 in `ch05-wall.txt`, step 2 in `ch05-test-buffer.txt`, step 3
in `ch05-slow.txt`, step 4 in `ch05-writable.txt`, step 5 in `ch05-grow.txt`, step 6 in `ch05-pause.txt` and
`ch05-drop.txt`, step 7 in `ch05-vm-slow.txt` and `ch05-vm-trace.txt` (and steps 4 to 6 in the VM in `ch05-vm-writable.txt`,
`ch05-vm-grow.txt`, `ch05-vm-pause.txt` and `ch05-vm-drop.txt`).
