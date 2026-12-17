//! mela: a fair, a crowd of a million in one place.
//!
//! The library the book "A Million Connections: Scalable Servers from
//! Scratch in Rust" builds, one chapter at a time. Chapter 1 adds `echo`:
//! an echo server that takes one phone at a time, then a thread per phone,
//! and the small client that calls it. Chapter 2 adds `nonblocking`: one
//! thread that asks every phone in turn. Chapter 3 adds `readiness`: one
//! thread that lets the kernel say which phones have something to read,
//! with select and poll, through `sys`, mela's first calls to the kernel
//! of its own. Chapter 4 adds `poller`, the kernel's own list of the lines
//! we watch (kqueue on the Mac, epoll on Linux), and `event_loop`, one
//! thread that serves only the lines the kernel hands back as lit. Chapter
//! 5 adds `buffer`, an input buffer that keeps the pieces of a message and
//! a write queue that keeps the part of a reply the kernel has not taken,
//! and `messages`, the event loop that serves whole messages with them.
//! Chapter 6 adds `timer`: the loop's monotonic clock and three ways to
//! keep timers (a sorted list, a binary heap and a hierarchical timing
//! wheel), so that the loop sleeps only until the nearest one and hangs up
//! on phones that have said nothing for too long. Chapter 7 adds `pool`,
//! the back room: worker threads that do the jobs that hold a thread (the
//! disk's fsync, a name lookup, a hash) while the loop goes on, and
//! `waker`, the line a worker uses to wake the loop when a job is done (a
//! pipe, an eventfd on Linux, kqueue's user event on the Mac). Chapter 8
//! adds `runtime`, mela's loop as a library over both kernels, which calls
//! back the functions it is handed; `executor`, futures and tasks on top of
//! it (`async`/`await`); and `desk`, one server written on it twice, with
//! callbacks and with tasks, and not one line that names a kernel. Chapter 9
//! adds `http`: an HTTP/1.1 server on the loop, its parser for requests
//! that arrive in pieces, keep-alive and pipelining, two clocks against
//! slow phones, and Chetan's HTTP phones. Chapter 10 adds `resp`, the
//! protocol Redis's clients speak, read as it arrives in pieces, and
//! `broker`: publish and subscribe on the loop, one message made once and
//! shared by every subscriber's write queue, the limits that cut off a
//! subscriber that does not read, and Chetan's 100,000 subscribers.
//! Chapter 11 adds `pgwire`, the startup message and simple query protocol
//! of PostgreSQL; `sql`, the six sentences of SQL mela reads; `store`, the
//! ScyllaDB way of keeping rows on one loop (a commit log with group
//! commit in the back room, a memtable, SSTables, compaction and replay);
//! `db`, the server that `psql` talks to; and `pgload`, Chetan's phones
//! that speak PostgreSQL's protocol, any number on one loop. Chapter 12
//! adds `echoload`: Chetan's phones for any echo server, mela's or another
//! runtime's, with the server's memory and CPU read between the parts of
//! the run. Chapter 15 adds `cores`, one loop on each core with four ways
//! to share the listening port (one listener in every loop, Linux's
//! `EPOLLEXCLUSIVE`, `SO_REUSEPORT`, or one loop that hands each call on);
//! `mailbox`, a lane between every pair of loops with chapter 7's wake-up
//! line; `shards`, chapter 11's database split so that each loop owns the
//! ids that leave its number as the remainder, and asks the owner by
//! message for the others; and `locked`, Karan's one table behind one lock
//! for every loop. Chapter 16 adds `limits`: the limits a million lines
//! meet (open files, the ports for a caller's own end, the listen queue,
//! TCP's memory), read from the kernel. Chapter 17 adds `shed`: the rules
//! for saying no early when the phones ask faster than the loops answer (a
//! bound on each phone's questions waiting and which one to refuse,
//! deadlines carried with each question, a bound on each shard's inbox,
//! and the door). It is learning code: not audited, and not meant to carry
//! real traffic.
#![deny(unsafe_code)]

pub mod broker;
pub mod buffer;
pub mod cores;
pub mod db;
pub mod desk;
pub mod echo;
pub mod echoload;
pub mod event_loop;
pub mod executor;
pub mod http;
pub mod limits;
pub mod locked;
pub mod mailbox;
pub mod messages;
pub mod nonblocking;
pub mod pgload;
pub mod pgwire;
pub mod poller;
pub mod pool;
pub mod readiness;
pub mod resp;
pub mod runtime;
pub mod shards;
pub mod shed;
pub mod sql;
pub mod store;
pub mod sys;
pub mod timer;
pub mod waker;
