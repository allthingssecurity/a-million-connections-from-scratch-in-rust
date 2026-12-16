# Chapter 14: war stories

## Chetan's load tool overflowed its stack against Netty

What happened: the first 100,000-phone run against Netty 4.2.22's echo server (epoll) ended with `thread '<unknown>'
(11049) has overflowed its stack` / `fatal runtime error: stack overflow, aborting` from `mela load --echo`, after
all 100,000 phones had connected (Netty itself printed `phones 100000`). The same tool and settings had run mela's
desk and, in chapter 13, six other servers without trouble.

The evidence: the crash came in the busy part, 10,000 phones sending again as soon as answered, and only against
Netty, whose 16 worker loops answer on other cores while the tool is still busy.

The cause, in `mela/src/echoload.rs` (mela 0.13.0): `serve` read the answers waiting on a phone and, for a busy
phone, called `ask`, which queued the next message and called `serve` again. When the answer was already in the
socket by the time `serve` read (a server on other cores), the chain never returned: one level for every answer in a
row. Each level held `serve`'s 4,096-byte read buffer, and a thread Rust spawns has 2 MiB of stack: about 512 levels.
Against a single loop the answer was never already there, so the chain was one or two levels deep. The fix in mela
0.14.0: `serve` is a loop around `serve_once`, which returns whether the phone should ask again; `queue` does the
asking's bookkeeping. The 100,000-phone run against Netty then finished with 0 wrong answers and 0 lines lost
(`results/raw/ch14-vm-side.txt`).

## Netty's listener could not bind: a client had borrowed port 10000

What happened: the first full run of `run.sh` stopped at the Netty trace with `bind(..) failed with error(-98):
Address already in use` for 127.0.0.1:10000, and the JVM stayed up after `run.sh` gave up.

The evidence: `ss -tan '( sport = :10000 )'` showed one socket, `TIME-WAIT 127.0.0.1:10000 127.0.0.1:10379`: a
`redis-benchmark` line from the step before had been given 10000 as its own port (the VM's port range is 1024 to
65535), and was still in TIME-WAIT.

The cause: Netty's epoll listener does not set `SO_REUSEADDR` unless asked, where Rust's `TcpListener::bind` and
Java's `ServerSocketChannel` set it on Linux, so a closed client line on the same address and port blocks the bind.
The fix: `NettyEcho.java` sets `ChannelOption.SO_REUSEADDR`, and `run.sh`'s clean-up kills any `NettyEcho` left
running under a killed `strace`.

## Netty is no longer edge-triggered

What happened: the chapter's brief said Netty's native epoll transport is edge-triggered by default. The trace of
Netty 4.2.22 adds each line with `EPOLLRDHUP` then `EPOLLIN|EPOLLRDHUP`, no `EPOLLET`.

The cause, in the source: 4.2's `EpollMode` is deprecated, "Netty always uses level-triggered mode"; 4.1.142 sets
`flags = Native.EPOLLET` in `AbstractEpollChannel`. `run.sh` traces both (`results/raw/ch14-vm-netty-trace.txt`).

## An append-only file in /tmp never waits for a disk

What happened: an early Redis `appendfsync always` test, with the file in `/tmp`, was as fast as `everysec`.

The cause: `/tmp` in the lab VM is a tmpfs, kept in memory, where `fdatasync` has nothing to wait for. `run.sh` keeps
the file under `code/lab/out/ch14/aof`, on the VM's disk.
