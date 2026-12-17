# A Million Connections: Scalable Servers from Scratch in Rust — the code

This is the code for the book **A Million Connections: Scalable Servers from Scratch in Rust**. The book is set at
a month-long riverside mela in the fictional town of Sangampur. The mela's lost-and-found service keeps one open
connection to every pilgrim's phone, so that a missing child's photo reaches every phone within seconds. On the
biggest bathing day, that is about a million phones. On the way there, the book builds `mela`: a server written
from scratch on the kernel's own calls, with no dependency but `libc`.

The seventeen chapters cover:

1. **One caller at a time:** a blocking echo server, then a thread per phone, measured at 1,000 and 10,000 threads,
   and why a million threads will not fit.
2. **Don't wait:** non-blocking sockets and a loop that asks every socket in turn, which serves thousands of phones
   on one thread and burns a whole core doing it.
3. **A lamp per line:** `select` (and its limit of 1,024) and `poll`, whose cost grows with every connection, idle
   or not.
4. **Only the lamps that are lit:** kqueue on the Mac and epoll on Linux, level- and edge-triggered, and the
   edge-triggered server that hangs.
5. **Half a message:** partial reads and writes, framing, a write queue per connection, and backpressure when a
   phone reads slowly.
6. **The alarm clock on the desk:** idle timeouts and retries; the loop sleeps until the nearest timer is due; a
   sorted list, a heap and a timing wheel measured at up to a million timers; and why timers use the monotonic clock.
7. **The back room:** work that blocks whatever the loop does (disk writes, `fsync`, name lookups, heavy sums) moves
   to a pool of worker threads, which wake the loop through a pipe, `eventfd` or kqueue's user event; how many
   workers help, and Karan's thread per job.
8. **One library, two kernels:** one loop library over kqueue and epoll, so the same server runs on the Mac and on
   Linux; callbacks, then `async`/`await` on a small executor of our own; checked against mio, the layer under
   Tokio (`code/referees/`).
9. **An HTTP/1.1 server:** requests parsed as they arrive in pieces, length and chunked bodies, keep-alive and
   pipelining, slow clients cut off by a deadline, files read in the back room; checked with `curl`, `ab` and `wrk`,
   and measured beside nginx with one worker.
10. **A message broker:** Redis's protocol (RESP) from zero, so `redis-cli` can `SUBSCRIBE` and `PUBLISH`; one
    photo sent to 100,000 subscribers, encoded once and shared rather than copied; the subscriber that never reads,
    cut off by hard and soft limits like Redis's own; measured beside `redis-server`.
11. **A tiny database server, the ScyllaDB way:** PostgreSQL's protocol, so `psql` connects; rows stored as ScyllaDB
    and Cassandra store them (a commit log synced in groups, a sorted table in memory, sorted files on disk, and
    compaction); a simulated power cut, and what each sync mode loses; one loop under up to 100,000 connections,
    measured beside PostgreSQL's process per connection.
12. **Node and Python:** libuv inside Node (its loop phases and its 4-thread pool), asyncio and uvloop; strace shows
    the same `epoll_pwait` mela uses; memory per connection at 100,000 connections, side by side with mela.
13. **Loops you cannot see: Go, Java and Erlang:** goroutines, virtual threads and Erlang processes look like a
    thread per connection, yet all wait in the same `epoll_pwait`; memory, CPU and threads measured at 100,000
    connections beside mela and Tokio.
14. **Servers you know: nginx, Redis, Netty, Kafka and ScyllaDB:** each traced in the lab VM (ScyllaDB described from
    its documentation and source, not run), and each part mapped onto the chapter of this book that built the same
    thing.
15. **Every core:** one loop per core; the thundering herd, `EPOLLEXCLUSIVE` and `SO_REUSEPORT`; Tokio's work
    stealing against loops that share nothing; chapter 11's database split into one shard per core, ScyllaDB's way,
    with messages between cores instead of locks; mela and Netty compared on the same cores.
16. **A million:** the limits Linux meets on the way (open files, ports, the listen queue), each raised with
    `code/lab/million-limits.sh`; a million connections from 64 loopback addresses on one loop, with mela's memory
    flat; every runtime at the largest count it holds; one photo to a million subscribers; the sharded database with a
    million connections open, and Little's rule.
17. **What goes wrong, and the close:** overload at a million connections, and saying no early (bounded queues,
    admission control, deadlines); goodput with and without shedding; WhatsApp, Phoenix and Mail.Ru; io_uring and
    kernel bypass as the next step; and the walk back to the one caller who had to wait.

## How the code is laid out

- `code/mela`: the library and the `mela` command.
- `code/chNN-*`: one folder per chapter, each with:
  - a README listing the chapter's runs as numbered steps;
  - `byhand.py`, every number the chapter works out by hand, in plain Python;
  - `run.sh`, which rebuilds mela, repeats the chapter's runs and checks the results.
- `code/lab`: the scripts that run the lab, including the Linux virtual machine from chapter 4 on.
- `results/raw/`: the outputs the book quotes.

Each chapter's code is a git tag, `ch01` to `ch17`. `git checkout chNN` gives mela as that chapter leaves it.

## Getting started

You need a terminal, git, a C linker and Rust. The linker comes with the build tools:
- on macOS, the Xcode Command Line Tools (`xcode-select --install`);
- on Ubuntu or Debian, `sudo apt install build-essential git curl python3 redis-tools postgresql-client`.

Then install Rust through rustup (https://rustup.rs), open a new terminal, and run:

```
git clone https://github.com/allthingssecurity/a-million-connections-from-scratch-in-rust scale-book
cd scale-book
git checkout ch01
cd code
cargo run -q --release -- --version
```

The book's "Before you start" chapter walks through each step, with what it printed on the author's Mac.

## The lab

Chapters 1 to 3 run on a Mac or on Linux. From chapter 4 on, the book needs Linux: epoll exists only there, and a
million connections needs limits that macOS raises only with administrator rights. The book's "Before you start"
chapter sets the lab up, with two choices:

- **Choice A, the lab VM on your Mac.** Install Lima (with Homebrew or from Lima's release archive, no administrator
  rights needed), then `sh code/lab/setup.sh vm` makes `mela-lab`, an Ubuntu 26.04 VM with 8 CPUs and 16 GiB, and
  installs the tools, Rust and the raised limits inside it. `sh code/lab/linux-box.sh stop` and `start` stop and
  start it.
- **Choice B, your own Linux machine** (a Linux laptop or desktop, a VM in UTM, VirtualBox or Parallels, or a cloud
  server; Ubuntu 24.04 or later). Clone this repository there and run `sudo sh code/lab/inside-lab-vm-setup.sh`,
  which installs the tools, Rust and the raised limits; "Before you start" says what it changes and how to undo it.
  Where a chapter runs a command in the lab VM, type it in your own machine's terminal instead.

| Chapters | Needs |
|---|---|
| 1 to 3 | a Mac or Linux machine, nothing else |
| 4 to 10 | Linux: Choice A or B, 4 CPUs and 8 GiB are enough (chapters 9 and 10 also install nginx, wrk and Redis) |
| 11 to 15 | Linux with 8 CPUs and 16 GiB (100,000 connections); they also install PostgreSQL, Node, uvloop, Go, Java, Erlang, Netty and Kafka |
| 16 and 17, a million connections | 8 CPUs and 16 GiB; `sudo sh code/lab/million-limits.sh apply` raises the limits inside Linux, and `undo` puts them back |

On a Mac, nothing needs `sudo`. Every server listens on 127.0.0.1 only, on ports 2300 to 2399.

## What it was run on

- **The Mac:** macOS 27.2.1 on an Apple M4 Pro, with Rust 1.100.1.
- **The Linux virtual machine:** Ubuntu 26.04 LTS (kernel 7.0.0-28) in Lima 2.2.0, with 8 CPUs and 16 GiB.
- **Choice B's check:** Ubuntu 24.04 LTS in a separate VM with 4 CPUs and 8 GiB, prepared with the setup script as a
  reader would, for chapters 4 and 5.

Times, rates and memory figures come from that one laptop and that one virtual machine; yours will differ, and each
chapter says which numbers move.

mela is learning code. It is not audited and not hardened.

## Trademarks

Linux is the registered trademark of Linus Torvalds in the United States and other countries. Apple, Mac and
macOS are trademarks of Apple Inc., registered in the United States and other countries. Redis is a registered
trademark of Redis Ltd. PostgreSQL and Postgres are registered trademarks of the PostgreSQL Community Association.
NGINX is a registered trademark of F5, Inc. Node.js is a trademark of the OpenJS Foundation. Python is a registered trademark of the Python Software
Foundation. Go is a trademark of
Google LLC. Java and Oracle are registered trademarks of Oracle and/or its affiliates. Erlang is a registered
trademark of Ericsson AB. Apache, Apache Kafka, Kafka, Apache Cassandra and Cassandra are trademarks of The Apache Software
Foundation. ScyllaDB is a trademark of ScyllaDB, Inc. Netty is
the name of the Netty project. Ubuntu is a registered trademark of Canonical Ltd. GitHub is a trademark of GitHub,
Inc. Other product names are trademarks of their owners. This book and mela are not affiliated with, sponsored by
or endorsed by any of the companies, foundations or projects named here.

## License

MIT; see `LICENSE`.
