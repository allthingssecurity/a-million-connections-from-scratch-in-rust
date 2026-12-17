# Chapter 11: A tiny database server, the ScyllaDB way

This folder holds chapter 11's scripts. The programs are in mela itself: `mela/src/pgwire.rs` (PostgreSQL's
startup message and simple query protocol, read and written), `mela/src/sql.rs` (the six sentences of SQL mela
reads), `mela/src/store/` (the commit log in `log.rs`, the SSTables in `table.rs`, and the memtable, group commit,
flushes, compaction, reads and replay in `mod.rs`), `mela/src/db.rs` (the server on chapter 8's loop),
`mela/src/pgload.rs` (Chetan's phones that speak PostgreSQL's protocol, on the loop), `mela/src/sys/disk.rs`
(plain `fsync`), and `mela/src/main.rs` (`mela db`, `mela powercut` and `mela load --db`).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch11-database/byhand.py` from the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch11-*.txt` (the lab VM's in
  `results/raw/ch11-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 7 and 10 run on your Mac, from the `code` folder, on `127.0.0.1` port 2354. Steps 8 and 9 run inside the lab
VM, `mela-lab`, from `~/work/scale-book/code`. Ctrl-C stops a server. Start the server first, then the phones.
`psql` is the one from "Before you start". `mela db` keeps its files in `ch11-database/data` unless `--dir` names
another folder; delete the folder to start empty (`rm -rf ch11-database/data`).

On Linux without the lab VM (your own Linux machine), every step runs as written. Step 9 needs PostgreSQL's server:
`sudo apt install postgresql`, then `sudo systemctl disable --now postgresql`, since step 9 starts its own, as you,
in a new folder.

```
# Step 1 (11.1 and 11.2): the tests of the protocol, the SQL and the store
cargo test -q --lib -- db:: pgwire:: sql:: store::

# Step 2 (11.1 and 11.2): the server, and psql. Terminal 1:
cargo run -q --release -- db
# terminal 2:
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "INSERT INTO notices VALUES (1, 'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.')"
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "SELECT * FROM notices WHERE id = 1"
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "SELECT count(*) FROM notices"
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "UPDATE notices SET notice = 'found' WHERE id = 1"
# The same in slow motion: stop the server, start it with --show, ask again.

# Step 3 (11.4 to 11.7): the store in slow motion: a memtable of 1 KiB, so
# that 40 notices make three SSTables and a compaction. Terminal 1:
cargo run -q --release -- db --dir ch11-database/small --memtable-kib 1 --compact-at 3 --show
# terminal 2 (one psql, 40 INSERTs; then a DELETE and the reads):
python3 -c "print(' '.join(f\"INSERT INTO notices VALUES ({i}, 'Notice {i}: a lost bag, a found child, a pilgrim asking at ghat {i % 9 + 1}.');\" for i in range(1, 41)))" > ch11-database/forty.sql
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -q -f ch11-database/forty.sql
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "DELETE FROM notices WHERE id = 3" -c "SELECT * FROM notices WHERE id = 3"
ls -l ch11-database/small

# Step 4 (11.3): one fsync a write, group commit, and periodic. Terminal 1,
# one at a time (Ctrl-C and rm -rf ch11-database/data between them):
cargo run -q --release -- db --commit each
cargo run -q --release -- db --commit group
cargo run -q --release -- db --commit periodic
cargo run -q --release -- db --commit each --sync plain
# terminal 2, against each:
cargo run -q --release -- load --db --phones 100 --busy 100 --reads 0 --for 5

# Step 5 (11.8): the crash. Terminal 1:
cargo run -q --release -- db --witness
# terminal 2 (1,000 phones, an INSERT every 100 ms each, for 15 s):
ulimit -n 30000
cargo run -q --release -- load --db --phones 1000 --every 100 --for 15 --acked ch11-database/acked.txt
# terminal 3, about 12.5 s after you started the phones (they wait 2.5 s,
# then insert for 10 s; run.sh kills at 12.5 s):
pkill -9 -f "mela db"
# for the power cut, only then (skip it for kill -9 alone):
cargo run -q --release -- powercut --dir ch11-database/data
# terminal 1 again: start the server on the same folder, then in terminal 2:
cargo run -q --release -- db
cargo run -q --release -- load --db --check ch11-database/acked.txt
# With --commit periodic in both server commands for the periodic runs.
# With periodic, what the power cut takes depends on when the kill lands:
# the server syncs every 10 s from its start, and the cut takes what was
# written since the last sync, from a little to 10 s of inserts.

# Step 6 (11.9): the ladder: N phones, each one query a second, half
# INSERTs and half SELECTs. Both terminals: ulimit -n 30000 first.
cargo run -q --release -- db
cargo run -q --release -- load --db --phones 10000 --every 1000 --for 10
# (and --phones 100, --phones 1000; rm -rf ch11-database/data between runs)

# Step 7 (11.9): where one loop is full: every phone asks again as soon as
# it is answered, and Chetan's tool uses 4 threads, each with its own loop.
cargo run -q --release -- load --db --phones 1000 --busy 1000 --for 8 --threads 4
# (and --phones 100 --busy 100, --phones 10000 --busy 10000.) With 10,000:
# where the loop's time goes, in terminal 3, about 4 s after the phones
# began, the Mac's sample tool on the server for 2 s:
sample $(pgrep -f 'mela db') 2

# Step 10 (11.9 and 11.10), optional: PostgreSQL's own server and pgbench
# on the Mac, from Homebrew (brew install postgresql@19, which puts initdb,
# postgres and pgbench in your PATH). As you, in a new folder, on port
# 2390, with room for 1,100 connections. Terminal 1:
initdb -D /tmp/pg -U khoya --auth=trust
postgres -D /tmp/pg -p 2390 -c listen_addresses=127.0.0.1 -c unix_socket_directories=/tmp/pg -c max_connections=1100
# terminal 2 (and --phones 100):
psql -h 127.0.0.1 -p 2390 -U khoya -d postgres -c "CREATE DATABASE desk"
psql -h 127.0.0.1 -p 2390 -U khoya -d desk -c "CREATE TABLE notices (id bigint PRIMARY KEY, notice text)"
ulimit -n 30000
cargo run -q --release -- load --db --port 2390 --phones 1000 --every 1000 --for 10 --pace 64
# terminal 3, while the phones are on the line: the memory of the
# postmaster's children, each page counted once (the first number of the
# last TOTAL line; divide it by the phones):
footprint $(pgrep -P "$(head -n 1 /tmp/pg/postmaster.pid)" | sed 's/^/-p /') | grep TOTAL | tail -n 1
# Ctrl-C in terminal 1 stops PostgreSQL; then rm -rf /tmp/pg.
# pgbench against mela db (terminal 1: cargo run -q --release -- db):
cat > ch11-database/insert.sql <<'EOF'
\set id random(1, 1000000)
INSERT INTO notices VALUES (:id, 'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.');
EOF
pgbench -h 127.0.0.1 -p 2354 -U khoya -n -M simple -f ch11-database/insert.sql -c 100 -j 4 -T 5 desk
```

Inside the lab VM, after `sh code/lab/linux-box.sh setup limits postgresql` on the Mac (the open-file limit, and
PostgreSQL's server from Ubuntu's packages, its own service stopped):

```
# Step 8 (11.9): the ladder to 100,000 phones; the server listens on 10
# ports, 10000 to 10009, so the phones' addresses do not run out.
mela-lab$ ulimit -n 250000
mela-lab$ cargo run -q --release -- db --port 10000 --ports 10
mela-lab$ cargo run -q --release -- load --db --port 10000 --ports 10 --phones 100000 --every 1000 --for 10 --threads 4
# Every phone busy (section 11.9's VM numbers), 1,000 and up:
mela-lab$ cargo run -q --release -- load --db --port 10000 --ports 10 --phones 1000 --busy 1000 --for 8 --threads 4

# Step 9 (11.10): PostgreSQL, as you, in a new folder, with room for
# 10,100 connections; the same phones, 64 opening at a time.
mela-lab$ /usr/lib/postgresql/18/bin/initdb -D /tmp/pg -U khoya --auth=trust
mela-lab$ /usr/lib/postgresql/18/bin/postgres -D /tmp/pg -p 5432 -c listen_addresses=127.0.0.1 -c unix_socket_directories=/tmp -c max_connections=10100
mela-lab$ psql -h 127.0.0.1 -U khoya -d postgres -c "CREATE DATABASE desk"
mela-lab$ psql -h 127.0.0.1 -U khoya -d desk -c "CREATE TABLE notices (id bigint PRIMARY KEY, notice text)"
mela-lab$ cargo run -q --release -- load --db --port 5432 --phones 1000 --every 1000 --for 10 --pace 64
# 10,000 did not fit in the lab VM's 16 GiB (section 11.10): the kernel ran
# out of memory, the postmaster died, and its backends stayed. Try it only
# in the VM, then stop what is left:
mela-lab$ cargo run -q --release -- load --db --port 5432 --phones 10000 --every 1000 --for 10 --pace 64
mela-lab$ pkill -9 -u "$(id -u)" -x postgres
mela-lab$ rm -rf /tmp/pg
```

`run.sh` does all of this, five runs of each timed step, and checks the facts the chapter quotes.
