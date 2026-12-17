# Chapter 17: What goes wrong, and the close

This folder holds chapter 17's scripts. The programs are in mela itself: `mela/src/shed.rs` (the rules for saying no
early: a bound on each phone's questions waiting and which one to refuse, the deadline a question carries, and the
door), `mela/src/db.rs` (`drive_ahead`: with any rule on, each phone's line is read ahead into its list, its answers
are sent before more is read, and it gets one run a turn; `--work`), `mela/src/shards.rs` (a deadline that crosses a
lane, and a bound on each inbox), `mela/src/pgwire.rs` (`fatal_response`), and Chetan's new phones in
`mela/src/pgload.rs` (`--open`, `--patience`, `--carry`, `--series`).

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch17-what-goes-wrong/byhand.py` from the `code` folder; `--answers` adds the answers to "Your
  turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch17-*.txt` (the lab VM's in
  `results/raw/ch17-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 9 run on your Mac, from the `code` folder, on `127.0.0.1`: the database on port 2354. Step 10 runs inside
the lab VM, `mela-lab`, from `~/work/scale-book/code`. Ctrl-C stops a server. Start the server first, then the
phones, and raise the open-file limit in each terminal that runs a server or 10,000 phones (`ulimit -n 30000`). The
database keeps its files in `ch17-what-goes-wrong/data` here; delete the folder after each run (`rm -rf
ch17-what-goes-wrong/data`). Between two runs of 10,000 phones, wait about 30 seconds, so that the Mac has let go of
the last run's lines (chapter 4).

On Linux without the lab VM (your own Linux machine, Choice B), every step runs as written; for step 7 use
`ss -tn` in place of `netstat -an -p tcp` (its second column is the same Recv-Q).

```
# Step 1 (17.5): the rules' tests
cargo test --release --lib -- shed:: db::

# Step 2 (17.2): what one loop answers when it is never idle, each
# question with 1,500 rounds of chapter 15's fingerprint. Terminal 1:
cargo run -q --release -- db --work 1500 --dir ch17-what-goes-wrong/data
# terminal 2 (1,000 of the 10,000 phones ask again as soon as answered):
cargo run -q --release -- load --db --phones 10000 --threads 4 --busy 1000 --reads 90 --for 5

# Step 3 (17.2): the calm run, every phone every 2 s. Terminal 1 as in
# step 2; terminal 2:
cargo run -q --release -- load --db --phones 10000 --threads 4 --open --patience 2000 --carry --reads 90 --for 20 --series --every 2000

# Step 4 (17.3 and 17.4): twice what the loop answers, with no rules.
# Terminal 1 as in step 2; terminal 2, the same phones every 500 ms:
cargo run -q --release -- load --db --phones 10000 --threads 4 --open --patience 2000 --carry --reads 90 --for 20 --series --every 500

# Step 5 (17.5): the same, with a bound of one question a phone.
# Terminal 1, one at a time; terminal 2 as in step 4:
cargo run -q --release -- db --work 1500 --max-queue 1 --shed newest --dir ch17-what-goes-wrong/data
cargo run -q --release -- db --work 1500 --max-queue 1 --shed oldest --dir ch17-what-goes-wrong/data

# Step 6 (17.6): deadlines, alone and with the bound. Terminal 1, one at
# a time; terminal 2 as in step 4:
cargo run -q --release -- db --work 1500 --deadlines --dir ch17-what-goes-wrong/data
cargo run -q --release -- db --work 1500 --deadlines --max-queue 1 --shed oldest --dir ch17-what-goes-wrong/data

# Step 7 (17.3): where the questions wait. During step 4 (and again
# during step 6's second server), about 10 s in, terminal 3: the server's
# side of each line, its Recv-Q (the second column), added up
netstat -an -p tcp | awk '$4 == "127.0.0.1.2354" && $6 == "ESTABLISHED" {n++; s += $2} END {print n, "lines,", s, "bytes"}'

# Step 8 (17.8): the door, with psql. Terminal 1:
cargo run -q --release -- db --max-phones 2 --dir ch17-what-goes-wrong/data
# terminal 2: two phones on the line for 4 s
cargo run -q --release -- load --db --phones 2 --threads 1 --every 500 --for 4
# terminal 3, meanwhile, and again after they have gone:
psql -h 127.0.0.1 -p 2354 -U khoya -d desk -c "SELECT count(*) FROM notices"

# Step 9 (17.14): the last notice. Terminal 1:
cargo run -q --release -- db --dir ch17-what-goes-wrong/data
# terminal 2:
psql -h 127.0.0.1 -p 2354 -U khoya -d desk
\timing on
INSERT INTO notices VALUES (1, 'Gudiya, 5 years, red frock: found, with her family.');
SELECT * FROM notices WHERE id = 1;

# Step 10 (17.10, in the lab VM, with chapter 16's limits: sudo sh
# lab/million-limits.sh apply ports queue, and undo after): a million
# phones every 10 s, then every 5 s, without the rules, with them, and
# with the door at 500,000 (--max-inbox 10000 with the rules); the
# script runs all five and puts the limits back:
RUNS=1 ONLY="version million" sh ch17-what-goes-wrong/run.sh vm
```
