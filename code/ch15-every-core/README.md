# Chapter 15: Every core (many loops)

This folder holds chapter 15's scripts. The programs are in mela itself: `mela/src/cores.rs` (one loop on each of N
threads, and the four ways to share the listening port: `shared`, `exclusive`, `reuseport`, `hand`),
`mela/src/mailbox.rs` (a lane between every pair of loops, with chapter 7's wake-up line), `mela/src/shards.rs`
(chapter 11's store split into one shard per loop; a question about another shard's id goes there as a message),
`mela/src/locked.rs` (Karan's: one table behind one lock for every loop), `mela/src/db.rs` (`serve_shards` and
`serve_locked`), `mela/src/sys/connect.rs` (`listen_reuseport`), `mela/src/sys/epoll.rs` (`watch_exclusive`), and
the tools' new options in `mela/src/echoload.rs` (`--mixed`) and `mela/src/pgload.rs` (`--shard-aware`). Tokio's
referee, `code/referees/tokio-echo/`, takes a third argument, the same extra work a message as `--work`, and chapter
14's Netty referee, `code/referees/netty-echo/`, a fourth, its number of worker loops. `mela desk --short-reads`
(`mela/src/desk.rs`) skips the read that only hears "not now" after a short read (section 15.4).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch15-every-core/byhand.py` from the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch15-*.txt` (the lab VM's in
  `results/raw/ch15-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 6 run on your Mac, from the `code` folder, on `127.0.0.1`: the desk on port 2300, Tokio on 2390, the
database on 2354 and its shards' own ports on 2360 to 2363. Steps 7 to 9 run inside the lab VM, `mela-lab`, from
`~/work/scale-book/code`. Ctrl-C stops a server. Start the server first, then the phones, and raise the open-file
limit in each terminal that runs a server or 10,000 phones (`ulimit -n 30000`). The database keeps its files in
`ch15-every-core/data` here; delete the folder after each run (`rm -rf ch15-every-core/data`).

On Linux without the lab VM (your own Linux machine, Choice B), every step runs as written, `exclusive` works there
too, and `taskset` (from `util-linux`) pins the server and the tool as `run.sh` does.

```
# Step 1 (15.2 and 15.3): one port, four loops, three ways on the Mac
# (shared, hand, reuseport). Terminal 1, one at a time:
cargo run -q --release -- desk --loops 4 --accept shared
cargo run -q --release -- desk --loops 4 --accept hand
cargo run -q --release -- desk --loops 4 --accept reuseport
# terminal 2, against each (the server prints its loops' counts each second):
cargo run -q --release -- load --echo --phones 10000 --threads 4 --every 1000 --for 2 --quiet 1

# Step 2 (15.4): one loop, then 2, 4 and 8. Terminal 1, one at a time:
cargo run -q --release -- desk
cargo run -q --release -- desk --loops 2 --accept hand
cargo run -q --release -- desk --loops 4 --accept hand
cargo run -q --release -- desk --loops 8 --accept hand
# terminal 2 (600 phones, each sending again as soon as answered):
cargo run -q --release -- load --echo --phones 600 --threads 4 --busy 600 --for 4 --quiet 1
# terminal 3, meanwhile: what the Mac's kernel uses
top -l 2 -s 1 -pid 0 -stats pid,command,cpu

# Step 3 (15.5 and 15.6): four loops against four Tokio workers, even and
# uneven. Terminal 1, one at a time:
cargo run -q --release -- desk --loops 4 --accept hand
(cd referees/tokio-echo && TOKIO_WORKER_THREADS=4 cargo run -q --release -- 2390 1 0)
cargo run -q --release -- desk --loops 4 --accept hand --work 2000
cargo run -q --release -- desk --loops 4 --accept shared --work 2000
(cd referees/tokio-echo && TOKIO_WORKER_THREADS=4 cargo run -q --release -- 2390 1 2000)
# terminal 2: even (600 busy phones) against the first two; add --port 2390 for Tokio
cargo run -q --release -- load --echo --phones 600 --threads 4 --busy 600 --for 5 --quiet 1
# uneven (4 busy phones among 2,000) against the last three
cargo run -q --release -- load --echo --phones 2000 --threads 4 --busy 4 --every 1000 --mixed --for 6 --quiet 1

# Step 4 (15.7 and 15.8): four shards, and psql. Terminal 1:
cargo run -q --release -- db --shards 4 --dir ch15-every-core/data
# terminal 2: eight notices, ids 1 to 8, in one psql line (so one shard
# takes them all and sends six on), then one read, a range and a count:
q=; for i in 1 2 3 4 5 6 7 8; do q="$q INSERT INTO notices VALUES ($i, 'Notice $i');"; done
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -q -c "$q"
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "SELECT * FROM notices WHERE id = 5" -c "SELECT * FROM notices WHERE id BETWEEN 3 AND 6"
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "SELECT count(*) FROM notices"
# the shards' report is the end of each shard's last line in terminal 1:
# "...; sent to other shards: N, answered for other shards: N"

# Step 5 (15.9 to 15.11): the database four ways. Terminal 1, one at a time:
cargo run -q --release -- db --dir ch15-every-core/data
cargo run -q --release -- db --shards 4 --dir ch15-every-core/data
cargo run -q --release -- db --shards 4 --shard-port 2360 --dir ch15-every-core/data
cargo run -q --release -- db --locked 4 --dir ch15-every-core/data
# terminal 2: the ladder (each phone one query a second), against each;
# add --shard-aware against the third
cargo run -q --release -- load --db --phones 1000 --every 1000 --for 10 --threads 4
# and as fast as they can
cargo run -q --release -- load --db --phones 1000 --busy 1000 --for 8 --threads 4

# Step 6 (15.12): the crash, per shard. Terminal 1:
cargo run -q --release -- db --shards 4 --witness --dir ch15-every-core/data
# terminal 2 (1,000 phones, an INSERT every 100 ms each; kill -9 the
# server from terminal 3 after about 10 s: kill -9 $(pgrep -f 'mela db'))
cargo run -q --release -- load --db --phones 1000 --every 100 --for 15 --reads 0 --acked ch15-every-core/acked.txt
# for the power cut, before the restart, each shard's folder:
for k in 0 1 2 3; do cargo run -q --release -- powercut --dir ch15-every-core/data/shard-$k; done
# terminal 1 again, the same folder; then terminal 2:
cargo run -q --release -- db --shards 4 --dir ch15-every-core/data
cargo run -q --release -- load --db --check ch15-every-core/acked.txt

# Step 7 (15.3, in the lab VM): the four ways at 10,000 and 100,000 phones,
# the server on CPUs 0-3 and the tool on CPUs 4-7. From the Mac:
sh lab/linux-box.sh shell
# then in the VM (~/work/scale-book/code), terminal 1, one at a time:
ulimit -n 250000
taskset -c 0-3 cargo run -q --release -- desk --loops 4 --accept exclusive --port 10000
# terminal 2:
ulimit -n 250000
taskset -c 4-7 cargo run -q --release -- load --echo --port 10000 --phones 100000 --from-ips 64 --threads 4 --every 1000 --for 2 --quiet 1

# Step 8 (15.4, in the lab VM): like for like with chapter 14's Netty,
# four loops each (Netty: four worker loops and its one boss loop), the
# same 100,000 phones as chapter 14; then the same with --short-reads.
# Build the Netty classes as chapter 14's README does (its javac line, into
# lab/out/ch14/netty). Terminal 1, one at a time:
taskset -c 0-3 cargo run -q --release -- desk --loops 4 --accept hand --port 10000
taskset -c 0-3 cargo run -q --release -- desk --loops 4 --accept hand --short-reads --port 10000
taskset -c 0-3 java -cp "$(ls ~/netty/4.2.22.Final/*.jar | tr '\n' ':')lab/out/ch14/netty" NettyEcho epoll 10000 1 4
# terminal 2 (PID: the server's, from pgrep):
taskset -c 4-7 cargo run -q --release -- load --echo --port 10000 --phones 100000 --from-ips 64 --every 10000 --busy 10000 --for 10 --threads 4 --watch PID
# and the system calls a message costs, terminal 3 during a shorter run:
sudo strace -f -c -p PID

# Step 9 (15.11, in the lab VM): the database four ways up to 100,000
# phones, and everything else at once:
RUNS=1 sh ch15-every-core/run.sh vm
```
