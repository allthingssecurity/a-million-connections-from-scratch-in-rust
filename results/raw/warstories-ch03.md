# War stories, chapter 3

## 1. A run.sh that would not stop

What happened: while writing the chapter, a full `run.sh` was stopped with `kill` (SIGTERM) to rebuild mela. Two
minutes later a second `run.sh` refused to start ("a port in 2300-2399 is busy"), and `ps` showed the first one still
alive, now started by process 1, starting a fresh poll server and Chetan's 99 phones for its next run.

Evidence: `ps -o pid,ppid,command` listed the first `sh code/ch03-a-lamp-per-line/run.sh` with parent 1 and two
children, `mela echo --port 2300 --poll` and `mela load --port 2300 --phones 99 --hold 14`, after the kill.

Cause: the script's line `trap cleanup EXIT INT TERM`. A trap on TERM replaces the shell's own action (exit) with the
trap's commands; `cleanup` stopped the servers it knew about and returned, and the shell carried on with the next
line. Only `kill -9` stopped it.

Fix: `trap cleanup EXIT` and `trap 'cleanup; exit 1' INT TERM`. Chapter 2's `run.sh` has the same line (reported to
the lead; not changed here).

## 2. "poll" on the Mac has a ceiling of its own

The chapter's plan said poll takes a list "with no limit". A probe found that the Mac's `poll` returns EINVAL for
more than 10,240 entries (OPEN_MAX), and also for more entries than the open-file limit (`ulimit -n`)
(research/notes-ch03.md, 3). The chapter's 10,000 phones and the listening socket are 10,001 entries, under it. The
text says so in a box.

## 3. A timeout of 0 that does not keep the thread busy

Run with poll's timeout at 0 (it never waits), the loop at 100 silent phones used about 65% of one core, not 100%:
the Mac's `poll` spends part of each call off the CPU even when told not to wait. These runs do not show why. The
chapter therefore divides the CPU time, not the clock time, by the number of calls (`results/raw/ch03-look-*.txt`).
