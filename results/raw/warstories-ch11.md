# Chapter 11: what went wrong on the way (the Mac, 2026-12-16)

## A thousand phones at once, and PostgreSQL

The first try of the PostgreSQL ladder opened 1,000 phones at once against
PostgreSQL 19.0 (Homebrew, max_connections 1100). Chetan's tool counted 487
of them refused (the connection was reset before the startup was answered):
the postmaster starts one backend process after another, and the kernel's
queue of calls waiting for it to accept filled. mela's server, on the same
Mac, took all 1,000 at once. From then on the tool opens PostgreSQL's phones
64 at a time (`--pace 64`): all 1,000 connected, every run. The second try
counted errors too: duplicate keys, because PostgreSQL keeps its table
between runs and refuses a second row with the same id (mela replaces it, as
Cassandra and ScyllaDB do). run.sh now empties the table (TRUNCATE) before
each run.

## Ctrl-C that a background server ignores

run.sh started `mela db` in the background of a non-interactive sh and
stopped it with SIGINT. It never stopped: a shell without job control starts
background jobs with SIGINT and SIGQUIT ignored (POSIX, "Shell Command
Language", 2.11), and the run hung in `wait`. run.sh stops servers with
SIGTERM.

## Ten thousand busy phones on the Mac

With 10,000 phones each asking again the moment it was answered, mela db's
loop answered fewer queries a second than with 1,000 (about 61,000 against
67,500), and used 85% of a core, not 100%. macOS sample(1) on the loop's
thread: most samples inside __sendto, the kernel sending the replies
(results/raw/ch11-busy.txt, the "== sample" line).

## One run that did not start

The first full run of the commit step stopped in the third run of
`--commit group --sync plain`: run.sh waited for the server's line "before
the first phone" and it did not come in time. run.sh now prints the last
lines of the server's log when that happens; the step was run again.

## The lab VM: a phone on the server's port

The VM ladder stopped at the first 100,000-phone run: `mela db` could not
listen on 127.0.0.1:10002, "Address already in use". The lab's port range is
1024 to 65535, so the kernel had given one of the 10,000-phone run's phones
port 10002 as its own; after it hung up, its line waited a minute
(TIME-WAIT), and the port was taken. The same happened to PostgreSQL on
5432 after the 100,000-phone runs. run.sh now waits, in the VM, until no
line uses the servers' ports before it starts one.

## The lab VM: 10,000 phones and PostgreSQL

The first try ran 10,000 phones against PostgreSQL five times, like the
smaller steps. The VM's 16 GiB ran out at about 5,000 processes; the kernel's
out-of-memory killer killed a backend, the postmaster was gone, and about
4,000 backends were left running with parent 1, holding 13 GiB, until they
were killed by hand. run.sh now tries 10,000 once (results/raw/ch11-vm-pg.txt,
"10,000 phones"), writes down the processes and the memory every second, and
kills what is left. The kernel's log of the kills is not complete: each kill
prints a list of every process, and systemd-journald reported "/dev/kmsg
buffer overrun, some messages lost".

## Editing run.sh while it ran

A rerun of the commit step ended with "un: command not found": sh reads a
script as it goes, and run.sh was edited during the run. The results file
was already complete; the run was not repeated for that. Do not edit run.sh
while it runs.

## The 40th notice, answered and then deleted with its segment (2026-12-17)

A reader of the first edition compared `ch11-store.txt` (README step 3's
slow motion, 40 INSERTs in one `psql -c`) with their own run and found
that the saved run had a log of 17 bytes after the compaction, where
theirs had 99. In the saved run the 40th notice was appended "(1 sync
calls)" right after "frozen ... (segment 4)", so into segment 3's file;
the flush of the third memtable then deleted segment 3, and the notice,
answered `INSERT 0 1`, was only in memory until the fourth memtable's
flush. A crash in between would have lost an acknowledged write.

The cause: `Store::logged` answered a log job's writes before it froze a
full memtable. With 40 statements in one query, the answer to the 39th
ran the 40th at once, inside the answer; `put` and `log_work` saw the old
memtable's segment, 3. The reader's own run used `psql -f`, one query a
statement, so the 40th came later, after the freeze, and went to segment
4. The fix freezes before the answers. A new test,
`store::tests::every_answered_write_outlives_the_flushes`, chains 100
writes this way with a memtable of 300 bytes, opens the store again from
its files, and reads back all 100; before the fix it failed at id 97.
The crash runs of section 11.8 were not affected: Chetan's phones send
one query and wait for its answer.
