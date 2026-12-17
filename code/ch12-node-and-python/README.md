# Chapter 12: Node and Python

This folder holds chapter 12's scripts. The servers it measures are in `code/referees/`: `node/echo.js`, Node's echo
server, and `python/echo.py`, Python's, on asyncio's own loop or, with `--uvloop`, on uvloop's. mela's side is
chapter 8's `mela desk`. Chetan's tool for all of them is new in mela 0.12.0: `mela load --echo`
(`mela/src/echoload.rs`), phones that send Gudiya's announcement as one message and wait for it back, with the
server's memory and CPU read between the parts of the run (`--watch PID`, `mela/src/sys/memory.rs`).

- `phases.js`: one file read, and from its callback a timer of 0 ms and an "immediate", to see the order of Node's
  phases.
- `pool.js`: eight hashes for libuv's back room, then a file read and a name lookup, which wait for it too, and two
  pings on a TCP line, which do not.
- `one-job.js`: one hash in the back room, to watch under strace in the lab VM.
- `block.js`: an echo server that, when asked, hashes or parses JSON on the loop's own thread, or hashes in the back
  room.
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch12-node-and-python/byhand.py` from the `code` folder; `--answers` adds the answers to "Your
  turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch12-*.txt` (the lab VM's in
  `results/raw/ch12-vm-*.txt`). It is for the author and the verifiers; you do not need it.

What you need on the Mac: Node.js (the author's Mac had v22.16.0 from nvm; any Node 22 does) and python3. uvloop goes
into a venv of its own in this folder, never into the system's Python (step 1). In the lab VM, Node and a venv with
uvloop come from the lab script: `sh code/lab/linux-box.sh setup node uvloop`, run on the Mac from the `scale-book`
folder. On your own Linux machine instead (Choice B), from the `scale-book` folder: `sudo sh
code/lab/inside-lab-vm-setup.sh node uvloop`, the same parts, and steps 8 to 11 as written.

Steps 1 to 7 run on your Mac, from the `code` folder, on `127.0.0.1` port 2300. Steps 8 to 11 run inside the lab VM,
`mela-lab`, from `~/work/scale-book/code`, on port 10000. Start the server first, then the phones; Ctrl-C stops a
server.

```
# Step 1 (12.6): uvloop in a venv of its own (about 18 MB; delete the folder
# when you are done: rm -rf ch12-node-and-python/venv)
python3 -m venv ch12-node-and-python/venv
ch12-node-and-python/venv/bin/pip install uvloop==0.24.0

# Step 2 (12.2): Node's phases
node ch12-node-and-python/phases.js

# Step 3 (12.3): the back room, with 4 threads (the default), 8 and 10
node ch12-node-and-python/pool.js
UV_THREADPOOL_SIZE=8 node ch12-node-and-python/pool.js
UV_THREADPOOL_SIZE=10 node ch12-node-and-python/pool.js

# Step 4 (12.7): what holds Node's loop. Terminal 1:
node ch12-node-and-python/block.js 2300
# terminal 2, a ping every 10 ms for 3 s:
cargo run -q --release -- call --framed --ping --times 300 --every 10
# terminal 3, at the same time, a request every 250 ms: hash, json or pool
cargo run -q --release -- call --framed --times 12 --every 250 hash
# Karan's try: Ctrl-C the server, start it with a back room of 64, and
# run terminals 2 and 3 again
UV_THREADPOOL_SIZE=64 node ch12-node-and-python/block.js 2300

# Step 5 (12.5): which call each server waits in on the Mac: start one
# server (step 6's), give it 100 phones, and look at its stack for 2 s.
# sample writes its report, a call graph of a few hundred lines, into the
# file named after -file (lab/out is the book's scratch folder)
cargo run -q --release -- load --echo --phones 100 --every 1000 --for 30 &
mkdir -p lab/out/ch12
sample PID 2 -file lab/out/ch12/sample.txt

# Step 6 (12.8): the four servers, one at a time, in terminal 1:
cargo run -q --release -- desk
node referees/node/echo.js 2300
python3 referees/python/echo.py 2300
ch12-node-and-python/venv/bin/python referees/python/echo.py 2300 --uvloop

# Step 7 (12.8): Chetan's 10,000 phones against the server in terminal 1
# (PID: its process number, from `pgrep -n node`, `pgrep -n python` or
# `pgrep -n mela`). The Mac's ports for the phones' end of each line wait
# 30 s after a run: rest that long between two runs.
ulimit -n 30000
cargo run -q --release -- load --echo --phones 10000 --every 1000 --busy 1000 --for 10 --threads 4 --watch PID
```

Inside the lab VM (`sh code/lab/linux-box.sh shell`, then `cd ~/work/scale-book/code` after the copy that "Before you
start" describes):

```
# Step 8 (12.4): Node under strace, one phone, one message. Terminal 1:
strace -f -tt -o node.trace node referees/node/echo.js 10000
# terminal 2:
cargo run -q --release -- call --port 10000 --framed
# then Ctrl-C in terminal 1, and read node.trace from accept4 on

# Step 9 (12.4): one job in Node's back room, under strace
strace -f -tt -e trace=clone3,eventfd2,epoll_pwait,epoll_ctl,write,read -o job.trace node ch12-node-and-python/one-job.js

# Step 10 (12.5 and 12.6): the same for asyncio and uvloop, terminal 1:
strace -f -tt -o asyncio.trace python3 referees/python/echo.py 10000
strace -f -tt -o uvloop.trace ~/venv-uvloop/bin/python referees/python/echo.py 10000 --uvloop

# Step 11 (12.8): a hundred thousand phones, from 64 addresses, against
# each server in turn (terminal 1 as in step 6, with port 10000 and
# ~/venv-uvloop for uvloop)
cargo run -q --release -- load --echo --port 10000 --phones 100000 --from-ips 64 --every 10000 --busy 10000 --for 10 --threads 4 --watch PID
```

The counts of every call each server makes while 5,000 phones talk (`results/raw/ch12-vm-calls.txt`) come from
`sudo strace -f -c -p PID`, in `run.sh`: Ubuntu lets a user trace only the programs that user starts under strace,
so attaching to a server that is already running needs sudo (inside the VM only).
