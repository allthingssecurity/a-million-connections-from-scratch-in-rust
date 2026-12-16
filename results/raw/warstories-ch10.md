# War stories, chapter 10

## 1. 100,000 phones took 24 seconds to subscribe to mela, and 1.5 to Redis

What happened: the first full pass in the lab VM subscribed 100,000 phones to `mela broker` in 24.0 s, to `mela
broker --copy` in 82.0 s, and to Redis 8.0.5's server in 1.5 s. The publishes themselves were not affected.

Cause: Rust's `TcpListener::bind` calls listen(2) with a queue of 128 answered calls (`ss -ltn` showed Send-Q 128
for mela's port, 65535 for Redis's, which run.sh starts with `--tcp-backlog 65535`). Chetan's four threads call one
phone after another, so the queue overflowed whenever the loop was busy answering SUBSCRIBEs; the kernel's counter
`TcpExtListenOverflows` was at 489, and a dropped call is tried again by its phone only a second later, which stops
that thread for the second.

Fix: `sys::connect::waiting_room` calls listen(2) again with 65,535 (the kernel caps it at its own limit), and
`mela broker` uses it. The next pass subscribed 100,000 phones in 1.3 s. The chapter tells this in section 10.5,
without the term chapter 16 teaches.

## 2. strace counted only 9 writes for 1,000 subscribers

What happened: the first strace pass, `-e trace=epoll_pwait,read,write,writev`, showed mela's loop making 749
`epoll_pwait` calls, 23 `read`s and 9 `write`s while 1,000 phones got the photo, and Redis's server a second thread
that called `write`, so run.sh's "one thread wrote" check failed for Redis.

Cause: Rust's `TcpStream` reads and writes with recv(2) and send(2), which strace shows as `recvfrom` and `sendto`;
the 9 `write`s were mela's log. Redis's second thread wrote once to something that is not a phone's line.

Fix: run.sh traces `recvfrom` and `sendto` too, with `-yy`, which names each call's file (`-y` alone shows a socket only as `socket:[N]`), names each thread from
`/proc/PID/task/TID/comm`, and counts only the threads that wrote to a TCP line.

## 3. A parallel chapter shared the build folder and the ports

What happened: a full Mac pass stopped with "a server port is busy". Another writer's worktree (chapter 11) was
running its own server and load on ports 2300 to 2399 and builds into the same `code/target`.

Fix: run.sh checks only this chapter's two ports (2379 and 2390) and copies the binary it built to its scratch folder
before it runs anything, checking that it says `mela 0.10.0`. The other chapter's load shared the Mac's CPUs during
the Mac's timings; those numbers are marked as varying.

## 4. The soft-limit test never cut the phone off at 256 KiB

What happened: a unit test with a soft limit of 256 KiB and a phone that never reads never saw the cut.

Cause: the Mac's kernel took about 600 to 670 KB off the queue into its own rooms between the two ends (the slow
phone's room was set to 4,096 bytes; its sending side's room still grows), so the queue dropped under the limit.

Fix: the test uses a soft limit of 1 MiB and 100 photos.

## 5. `linux-box.sh setup` refused to run from the worktree

The lab VM mounts the main checkout's lab folder, and `setup` checks it is run from there. The broker part was
installed with `linux-box.sh run . 'sh code/lab/inside-lab-vm-setup.sh broker versions'` instead. A reader runs it
from their own checkout, where `setup broker` works.

## 6. The VM's fan-out times moved by a third between passes

What happened: the first VM pass (with the queue of 128) gave mela's last phone at a median of 894 ms (867 to 946);
the pass the chapter quotes, after `waiting_room`, gave 1,254 ms (1,209 to 1,297). Redis's last phone moved less,
1,788 ms to 1,816 ms. Memory did not move: about one photo a phone with copies, a few dozen MiB shared.

Not traced. The Mac was running another chapter's load during both passes, and the lab VM shares its CPUs. The
chapter quotes one pass for all three servers, all measured in it, and marks the times as varying.

## 7. The VM's soft-limit run was never cut off with 330 photos

What happened: in the VM, `mela slow --photos 330` ran its 90 s and the phone stayed on the list, against mela and
against Redis alike.

Cause: Linux's kernel kept 2,584,666 bytes of the photos in its rooms (the Mac's about 670,000), so 330 photos,
10,152,450 bytes, left about 7.6 MB in the queue, under the soft limit of 8 MiB. Both servers were right.

Fix: run.sh sends 450 photos in the VM (13,844,250 bytes). When a soft-limit run ends, the slow phone's last read
finds 30,765 bytes and then two seconds of silence in the VM, where the Mac's found every byte and the end of the
line: the kernel's resending after a minute of a full room was not traced, and the chapter quotes the Mac's
accounting for every byte and the VM's queue at the cut.
