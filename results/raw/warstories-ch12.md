# Chapter 12: war stories

## An empty UV_THREADPOOL_SIZE gives one thread, not four

What happened: a first version of the pool run looped over `UV_THREADPOOL_SIZE=` (empty, meant as "not set"), 8 and
10. With the empty value the eight hashes finished one after another, about 130 ms apart on the Mac, and the file
read and the name lookup came last, after more than a second: a back room of one.

The evidence: with the variable not set at all, four hashes finished together, then the next four
(`results/raw/ch12-pool.txt`).

The cause, proved in the source: libuv v1.51.0 `src/threadpool.c` l.201-205, `val = getenv("UV_THREADPOOL_SIZE");
if (val != NULL) nthreads = atoi(val); if (nthreads == 0) nthreads = 1;`. An empty variable is set, `atoi("")` is
0, and 0 becomes 1. `run.sh` runs the default case without the variable.

## strace attaching stopped mela desk: EINTR from epoll_pwait

What happened: the system-call counts (`sudo strace -f -c -p PID` while 5,000 phones talk) worked for Node, asyncio
and uvloop and failed for mela: the desk printed `mela: error: Interrupted system call (os error 4)` one second
after strace attached and exited, and Chetan's 5,000 phones were all refused.

The evidence: in the lab VM, `mela desk` alone took the 5,000 phones (24,995 sent, 24,995 answered); started the
same way with `sudo strace -f -c -p` attached, it exited with os error 4.

The cause: attaching with ptrace interrupts a thread's wait, and `epoll_pwait` is never restarted after an
interruption (signal(7): epoll_wait and epoll_pwait fail with EINTR whatever SA_RESTART says). mela's
`Runtime::turn` (chapter 8) passed the error up with `?`. libuv and CPython retry on EINTR. The fix in mela 0.12.0
(`mela/src/runtime.rs`): an interrupted wait is a turn with nothing lit. The older loops in `event_loop.rs` and
`messages.rs` already retried; the library's loop did not.

## libuv adds a line to epoll without `epoll_ctl`

What happened: the first strace of Node's echo server showed `accept4`, then `epoll_pwait` already reporting the new
line, and no `EPOLL_CTL_ADD` anywhere; only the `EPOLL_CTL_DEL` at the end.

The evidence: `results/raw/ch12-vm-trace.txt`, Node and uvloop: an `io_uring_enter(16, 1, 1, ...)` right after each
`accept4`. In `ch12-vm-calls.txt`, 5,000 connections gave Node 5,000 `io_uring_enter` calls and 2 `epoll_ctl`.

The cause: libuv v1.51.0 `src/unix/linux.c` batches `EPOLL_CTL_ADD` and `EPOLL_CTL_MOD` through the kernel's
newer submission-queue interface (`UV__IORING_OP_EPOLL_CTL`, l.145; `uv__epoll_ctl_prep`, l.1246). The chapter
describes it in words; the interface itself is chapter 17's.

## The Mac's ports, shared with another writer's runs

What happened: the first Mac run of the side-by-side refused 3,844 of mela's 10,000 phones and 3,729 of Node's with
`Can't assign requested address (os error 49)`.

The evidence: `netstat` showed about 16,000 lines in TIME_WAIT, 10,000 of them to port 2390, which this chapter does
not use: the chapter 13 writer's run on the same Mac had taken most of the 16,384 ports for a phone's end.

The fix: `run.sh` now counts the ports in use on the whole Mac before each run (`room`) and waits until the next
run's phones fit, instead of counting only its own runs.
