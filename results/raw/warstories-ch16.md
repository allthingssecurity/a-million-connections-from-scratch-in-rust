# Chapter 16: war stories

## A million phones from 64 addresses slowed to a crawl past about 900,000

What happened: with Ubuntu's port range (32768 to 60999), 2,100,000 open files allowed and 64 caller addresses (room
for 64 × 28,232 = 1,806,848 calls), the first million-phone run connected about 790,000 phones in 10 s and then
slowed: about a thousand a second after 50 s, and under 400 a second near the end. The first try was stopped by hand
after about 200 s at about 920,000 phones, with the tool's four threads at 398% CPU, nearly all of it in the kernel.

The evidence: the run script's version of the same run (`results/raw/ch16-vm-ports-half.txt`, stopped after 60 s)
had 903,298 phones on the line at 60 s. 64 addresses × 14,116 odd ports in 32768 to 60999 = 903,424.

The cause: `bind` with port 0 (Chetan's tool binds each phone to its caller address before `connect`, `sys/connect.rs`
`connect_from`) picks the port in `inet_csk_find_open_port` (`net/ipv4/inet_connection_sock.c`, Linux 7.0). It
starts at a random odd offset ("We do the opposite to not pollute connect() users", `offset |= 1U`) and walks the odd
ports two at a time; only when the whole odd half is in use does it try the even half (`other_parity_scan`). As the
odd half filled, each walk got longer, and past 903,424 every bind walked all 14,116 odd ports of its address first.
`connect` without a bound port (`__inet_hash_connect`, `net/ipv4/inet_hashtables.c`) does the opposite and tries the
even half first. The fix in the chapter: the wide range, 1024 to 65535 (`million-limits.sh apply ports`): 64 ×
32,256 = 2,064,384 odd ports, and the same million connected in 8.8 s. The other fix, `IP_BIND_ADDRESS_NO_PORT`
(the lab's probe client used it), is described in a "For the curious" box and not used.

## A million phones calling at once took minutes through Rust's 128

What happened: with `--pace 0` (every phone calls without waiting for the one before it to be answered), a million
phones to `mela echo` with Rust's default listen backlog of 128 took 105.8 s in one try, and in another had only
about 140,000 on the line after 140 s. With the backlog raised to 4,096 (`--backlog 65535`, capped by somaxconn) it
took about 35 s, and with somaxconn at 65535 about 13 s.

The evidence: `nstat` `TcpExtListenOverflows` counted the calls the kernel dropped because the queue was full: 419
in the 105.8 s run, 1,224 in the slow one. The tool's `connect` is blocking (`sys/connect.rs`), so each dropped call
holds one of the tool's four threads for the 1 s retransmission timeout (and 3 s, then 7 s, if dropped again). The
server's loop was nearly idle while the threads waited. The runs vary a lot from one to the next: the run script
records one run with 128, stopped after 180 s (`results/raw/ch16-vm-queue.txt`).

## At its open-file limit, the tool could not read the server's memory

What happened: in the run that stopped at the tool's hard limit (524,273 phones, `results/raw/ch16-vm-files-hard.txt`),
the tool printed no "The server held" line and "resident 0 KiB" for itself.

The evidence and the cause: the tool reads the server's memory and its own from `/proc/PID/status`, which takes one
more file descriptor; at the limit, opening it failed with `EMFILE` as the phones' sockets had. The chapter quotes
the server's memory only from runs below the limit.

## The run script waited three minutes between runs for lines that never went away

What happened: the run script's `room` step (wait until no line of the earlier run is left on the server's port)
waited its full 3 minutes after a million-phone run.

The evidence: `ss -tan` showed two sockets in TIME-WAIT whose own port, picked from the wide range, happened to be
between 10000 and 10199, the range `room` looked at; and 1,372 TIME-WAIT sockets in all that stayed for minutes
with an empty timer column (`timer:(timewait,,0)`).

The fix: `room` now counts only lines whose own address is the server's (127.0.0.1) and that are not in TIME-WAIT.
The servers set `SO_REUSEADDR` (Rust's `TcpListener` does), so a TIME-WAIT line does not stop the next server from
listening.

## asyncio and Erlang held a million, and then the kernel stopped them

What happened: in the first run of the runtimes step, Python's asyncio and Erlang each connected and answered all
1,000,000 phones (in 34.6 s and 48.7 s), and then, in the 10 quiet seconds after, the kernel stopped each of them for
lack of memory. The tool printed `0 KiB` for asyncio's memory, and no memory line at all for Erlang.

The evidence: `dmesg` in the VM: `Out of memory: Killed process ... (python3) total-vm:6183232kB,
anon-rss:6105752kB` and `Out of memory: Killed process ... (beam.smp) total-vm:9349808kB, anon-rss:6144128kB`. Each
server held about 6 GB of its own, on top of the kernel's 8 GB for both ends of a million lines and the tool's 0.4
GB: more than the VM's 16 GiB. The run script's watchdog read free memory every half second and never saw it under
1 GiB (its lowest readings were 2.0 GB); the fall came between two readings.

The fix: the watchdog reads every tenth of a second, the run script clears the kernel's messages before each runtime
and counts the processes it stopped during the run, and asyncio and Erlang run at 700,000 phones, a stated cap for the
runtimes that do not fit a million in 16 GiB.

## The kernel's memory for Java's million read as almost nothing

What happened: in the runtimes step, the kernel's memory a connection came out right for every runtime but the three
on the JVM: 32 bytes for Java NIO, a negative number for Netty, 7,510 for virtual threads.

The cause: the run script counted the sockets in use from `/proc/net/sockstat`'s `TCP:` line, and waited for two
million (both ends of a million lines) before it read the kernel's memory. Java's servers listen on an IPv6 socket
even for 127.0.0.1, so the million sockets they accepted are counted in `/proc/net/sockstat6` instead. The script
never saw two million, waited until the count stood still, which was after the phones had hung up, and read the
memory then. The fix: count both files.
