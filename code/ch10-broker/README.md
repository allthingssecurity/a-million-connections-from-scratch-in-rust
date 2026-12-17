# Chapter 10: A message broker

This folder holds chapter 10's scripts. The programs are in mela itself: `mela/src/resp.rs` (RESP, the protocol
Redis's clients speak: values written, and commands read as they arrive in pieces), `mela/src/broker.rs` (publish
and subscribe on chapter 8's loop, the message made once and shared by every subscriber's write queue, the two
limits for a subscriber that does not read, and Chetan's phones), `mela/src/buffer.rs` (the write queue gained
`push_shared`), `mela/src/sys/connect.rs` (a call from a chosen 127.1.0.x address, for 100,000 phones in the lab VM),
`mela/src/sys/memory.rs` (`peak_kib`, the most memory the program has held) and `mela/src/main.rs` (`mela broker`,
`mela fanout` and `mela slow`).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch10-broker/byhand.py` from the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch10-*.txt` (the lab VM's in
  `results/raw/ch10-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 6 run on your Mac, from the `code` folder, on `127.0.0.1` port 2379 (Redis's server on 2390). Steps 7 to
9 run inside the lab VM, `mela-lab`, from `~/work/scale-book/code`. Ctrl-C stops a server or a subscribing
`redis-cli`. Start the server first, then the phones. `redis-cli` is the one from "Before you start" (Homebrew's, or
`code/lab/clients/bin/redis-cli`); steps 4 and 6 use Redis's server, which Homebrew's `redis` package brings
(`brew install redis`; without Homebrew, skip those two steps on the Mac and run them in the lab VM).

On Linux without the lab VM (your own Linux machine), every step runs as written. Install Redis's server with
`sudo apt install redis-server`, and stop the service Ubuntu starts (`sudo systemctl disable --now redis-server`),
since the steps run their own. For 100,000 phones, raise the open-file limit first, as in chapter 4.

```
# Step 1 (10.2 and 10.3): the parser's tests and the broker's
cargo test -q --lib resp
cargo test -q --lib broker

# Step 2 (10.4): the broker, and redis-cli. Terminal 1:
cargo run -q --release -- broker --show
# terminal 2 (it stays, waiting for messages; Ctrl-C ends it):
redis-cli -p 2379 SUBSCRIBE khoya-paaya
# terminal 3:
redis-cli -p 2379 PUBLISH khoya-paaya 'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.'
redis-cli -p 2379 PING
printf 'PING\r\n' | nc 127.0.0.1 2379

# Step 3 (10.5): 10,000 subscribers, the photo published 5 times. Terminal
# 1, one of (the second gives every subscriber its own copy):
cargo run -q --release -- broker
cargo run -q --release -- broker --copy
# terminal 2:
ulimit -n 20000
cargo run -q --release -- fanout --phones 10000
# Wait about 35 s between two runs (chapter 4: the Mac's ports).

# Step 4 (10.6): the same against Redis's server, with room for 110,000
# clients (its default, 10,000, is too few for 10,000 subscribers, the
# publisher and the PING phone). Terminal 1:
/usr/bin/time -l redis-server --port 2390 --bind 127.0.0.1 --save '' --appendonly no --maxclients 110000 --tcp-backlog 65535
# terminal 2:
ulimit -n 20000
cargo run -q --release -- fanout --port 2390 --phones 10000
redis-cli -p 2390 INFO commandstats | grep publish
redis-cli -p 2390 INFO memory | grep used_memory_peak:
# The text's memory figure for Redis is the most it held, as the kernel
# counts it: after Ctrl-C in terminal 1, `time` prints "maximum resident
# set size" in bytes (divide by 1,024 for KiB). used_memory_peak is Redis's
# own count of what it allocated, and smaller.

# Step 5 (10.7): the phone that never reads. Terminal 1:
cargo run -q --release -- broker
# terminal 2: photos until the hard limit, then 330 photos and a text a
# second until the soft limit's minute is up (on Linux, --photos 450:
# its kernel keeps about 2.6 MB of them, the Mac's about 0.7 MB)
cargo run -q --release -- slow
cargo run -q --release -- slow --photos 330

# Step 6 (10.8): the same against Redis's server (step 4's terminal 1)
cargo run -q --release -- slow --port 2390
cargo run -q --release -- slow --port 2390 --photos 330

# Step 7: on the Mac, from the scale-book folder, with ch10 checked out:
# start the lab VM, install Redis's server in it (once), copy this
# checkout into it, as ~/work/scale-book, and build mela there
sh code/lab/linux-box.sh start
sh code/lab/linux-box.sh setup broker
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'
# then, in the VM: limactl shell mela-lab, then cd ~/work/scale-book/code

# Step 8 (10.5 and 10.6): 100,000 subscribers in the VM. Terminal 1, one of:
ulimit -n 250000
../target/release/mela broker --port 10000
../target/release/mela broker --port 10000 --copy
redis-server --port 10001 --bind 127.0.0.1 --save '' --appendonly no --maxclients 110000 --tcp-backlog 65535
# terminal 2 (the phones call from 127.1.0.1 to 127.1.0.64):
ulimit -n 250000
../target/release/mela fanout --port 10000 --phones 100000 --readers 4 --from-ips 64
grep VmHWM /proc/$(pgrep -f 'mela broker')/status

# Step 9 (10.6): one thread does it: strace while 1,000 subscribers get the
# photo, and redis-benchmark against both servers
strace -f -yy -e trace=epoll_pwait,recvfrom,sendto,write,writev -o /tmp/broker.strace ../target/release/mela broker --port 10000
../target/release/mela fanout --port 10000 --phones 1000 --times 1
redis-benchmark -p 10000 -n 200000 -c 50 -q -t ping_mbulk
redis-benchmark -p 10000 -n 200000 -c 50 -q PUBLISH khoya-paaya hello

# Back on the Mac, when you are done for the day: stop the VM (if you go on
# to chapter 11, leave it running; it uses the VM too)
sh code/lab/linux-box.sh stop
```
