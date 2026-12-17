# Chapter 7: The back room

This folder holds chapter 7's scripts. The programs are in mela itself: `mela/src/pool.rs` (the back room: a fixed
number of worker threads that take jobs from one queue and put results on a done list, Karan's thread per job, the
jobs that block, and `mela jobs`' measurement), `mela/src/waker.rs` (the line a worker uses to wake the loop: a pipe,
an eventfd on Linux, kqueue's user event on the Mac, and `mela wake`'s measurement), `mela/src/sys/wake.rs` and
`mela/src/sys/kqueue.rs` (the kernel calls under them), `mela/src/messages.rs` (the event loop for whole messages,
now handing each message's register line, or its hash, to the back room, keeping replies in order, dropping results
for phones that have hung up, and pausing reading while the queue is full) and `mela/src/main.rs` (the `mela`
command: `echo --workers`, `--thread-per-job`, `--wake`, `--jobs-max`, `--hash`, `call --ping`, `call --framed
--photo`, `mela crowd`, `mela jobs` and `mela wake`).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  It also works the chapter's tiny examples. Optional: `python3 ch07-the-back-room/byhand.py` from the `code`
  folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch07-*.txt` (the lab VM's in
  `results/raw/ch07-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 8 run on your Mac, from the `code` folder, on `127.0.0.1` port 2300. Steps 9 and 10 run inside the lab VM,
`mela-lab`, from `~/work/scale-book/code`, on `127.0.0.1` port 10000. Ctrl-C stops a server. Start the server first,
then the phones. Steps 3 and 6 write a file, `register.txt` or `mela-jobs.tmp`, in the `code` folder; delete it
afterwards.

On Linux without the lab VM (your own Linux machine), every step runs the same with `--epoll` in place of `--kqueue`,
and `--wake eventfd` in place of `--wake user`.

```
# Step 1 (7.1): what blocks: each kind of job, done by the loop itself,
# one after another (the lookups ask your network's name server)
for job in fsync read hash; do
  cargo run -q --release -- jobs --job $job --jobs 200
done
cargo run -q --release -- jobs --job lookup --jobs 20

# Step 2 (7.3): one wake-up, 2,000 times, each way
cargo run -q --release -- wake --wake pipe --times 2000
cargo run -q --release -- wake --wake user --times 2000

# Step 3 (opening and 7.4): the desk's register, in the loop and in the
# back room. Terminal 1, one of:
cargo run -q --release -- echo --kqueue --messages
cargo run -q --release -- echo --kqueue --messages --register register.txt
cargo run -q --release -- echo --kqueue --messages --register register.txt --workers 4
# terminal 2:
cargo run -q --release -- call --framed --times 200 --every 10

# Step 4 (7.4): the desk and the ghat together. Terminal 1, one of:
cargo run -q --release -- echo --kqueue --messages --register register.txt
cargo run -q --release -- echo --kqueue --messages --register register.txt --workers 4
# terminal 2: 8 desk phones that send again as soon as their reply comes:
cargo run -q --release -- crowd --phones 8 --for 4
# terminal 3, at once: one ghat phone that sends empty messages:
cargo run -q --release -- crowd --ping --phones 1 --for 2

# Step 5 (7.5): how many workers, for a job that keeps a core busy and
# for a job that waits for the disk
for job in hash fsync; do
  for n in 1 2 4 8 16; do
    cargo run -q --release -- jobs --job $job --jobs 400 --workers $n
  done
done

# Step 6 (7.6): Karan's thread per job, against a pool of one worker a
# core (12 on the author's Mac: sysctl -n hw.ncpu), for 5,000 hashes; then
# 13,000 register lines at once, against a pool of 4, timed with
# /usr/bin/time -p (the thread per job keeps every core busy in the kernel
# for about half a minute, and writes 13,000 lines to mela-jobs.tmp)
cargo run -q --release -- jobs --job hash --jobs 5000 --workers 12
cargo run -q --release -- jobs --job hash --jobs 5000 --thread-per-job
/usr/bin/time -p cargo run -q --release -- jobs --job fsync --jobs 13000 --workers 4
/usr/bin/time -p cargo run -q --release -- jobs --job fsync --jobs 13000 --thread-per-job

# Step 7 (7.7): replies in order, and a phone that hangs up before its
# reply. Terminal 1:
cargo run -q --release -- echo --kqueue --messages --hash --workers 2 --show
# terminal 2:
cargo run -q --release -- call --framed --photo
cargo run -q --release -- call --framed --photo --hang-up

# Step 8 (7.7): a full queue: chapter 5's photo sender, one photo every
# 1 ms, against one worker. Terminal 1, one of:
cargo run -q --release -- echo --kqueue --messages --hash --workers 1
cargo run -q --release -- echo --kqueue --messages --hash --workers 1 --jobs-max 16
# terminal 2:
cargo run -q --release -- weak --gap 1 --read 65536 --for 4

# Step 9 (7.3 and 7.8): on the Mac, from the scale-book folder, with ch07
# checked out: start the lab VM, then copy this checkout into it, as
# ~/work/scale-book, and build mela there (chapter 4, step 4)
sh code/lab/linux-box.sh start
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'
# then, in the VM (limactl shell mela-lab, then cd ~/work/scale-book/code),
# steps 1, 2, 5 and 6 with --wake eventfd in place of --wake user. One
# desk message in slow motion, under strace. Terminal 1:
strace -f -tt -e trace=accept4,recvfrom,sendto,write,fsync,read,epoll_pwait,eventfd2,pipe2,epoll_ctl ../target/release/mela echo --epoll --port 10000 --messages --register register.txt --workers 1 --wake eventfd
# terminal 2 (another limactl shell mela-lab, cd ~/work/scale-book/code):
cargo run -q --release -- call --port 10000 --framed

# Step 10 (7.6): Karan's thread per job in the VM, 40,000 hashes at once,
# against a pool of 8; and the VM's limits on threads
cat /proc/sys/kernel/threads-max /proc/sys/vm/max_map_count
grep 'Max processes' /proc/self/limits
cargo run -q --release -- jobs --job hash --jobs 40000 --thread-per-job
cargo run -q --release -- jobs --job hash --jobs 40000 --workers 8
# Only when you are done with the VM for today (chapter 8 uses it again;
# leave it running if you go on):
sh code/lab/linux-box.sh stop
```

Every step's output is saved in `results/raw/`: step 1 in `ch07-blocks.txt`, step 2 in `ch07-wake.txt`, step 3 in
`ch07-wall.txt`, step 4 in `ch07-mix.txt`, step 5 in `ch07-sweep.txt`, step 6 in `ch07-karan.txt`, step 7 in
`ch07-care.txt`, step 8 in `ch07-full.txt`, step 9 in `ch07-vm-trace.txt` (and the VM's steps 1 to 6 in
`ch07-vm-blocks.txt`, `ch07-vm-wake.txt`, `ch07-vm-wall.txt`, `ch07-vm-mix.txt`, `ch07-vm-sweep.txt`), and step 10
in `ch07-vm-karan.txt`.
