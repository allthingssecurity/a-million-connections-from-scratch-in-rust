#!/usr/bin/env python3
"""Chapter 14, "Servers you know: nginx, Redis, Netty, Kafka and ScyllaDB":
every number the chapter works out by hand, worked out again. Python's
standard library only (3.9 or newer), so that a bug in mela's Rust cannot
both make a number and confirm it.

    python3 ch14-servers-you-know/byhand.py             (from the code folder)
    python3 ch14-servers-you-know/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet. Every run here is the lab
VM's (results/raw/ch14-vm-*.txt).
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
NGX_CONNECTIONS = 512     # nginx: worker_connections when not set
NGX_DELAY_MS = 500        # nginx: accept_mutex_delay when not set
NGX_POOL = 32             # nginx: threads in a thread_pool when not set
NETTY41_CHUNK = 8192 << 9  # Netty 4.1's pool: pages of 8 KiB, 2^9 to a chunk
TASK_QUOTA_MS = 0.5       # Seastar: --task-quota-ms
POLL_VM_US = 2000         # Seastar: busy-polling before it sleeps, in a VM
POLL_METAL_US = 200       # and on bare metal
SCYLLA_PERIOD_MS = 10000  # ScyllaDB: commitlog_sync_period_in_ms
CH11 = {"each": 3951.7, "group": 112860.2, "periodic": 234200.4}  # ch11-vm-commit.txt


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


def have(name):
    return os.path.exists(os.path.join(RAW, name))


def all_runs(text, what):
    """The median of the runs, and their range, from an 'all runs' line."""
    m = re.search(re.escape(what) + r", all runs: the median of the runs "
                  r"([\d.]+) [^(]*\(([\d.]+) to ([\d.]+)\)", text)
    return tuple(float(x) for x in m.groups()) if m else None


def section(text, name):
    """The part of a results file from '== name' to the next '== '."""
    parts = text.split(f"== {name}")
    return parts[1].split("\n== ")[0] if len(parts) > 1 else ""


def calls(text, name):
    """strace -c's count of one call, or None."""
    m = re.search(r"^ *[\d.]+ +[\d.]+ +\d+ +(\d+)(?: +\d+)? +" + name + r"$",
                  text, re.M)
    return int(m.group(1)) if m else None


def main():
    answers = "--answers" in sys.argv[1:]

    # 14.1: one request through a worker (Figure 14.1), from its accept4
    if have("ch14-vm-nginx-trace.txt"):
        t = raw("ch14-vm-nginx-trace.txt")
        part = section(t, "nginx.conf").split("from the accept to the close:")[1]
        rows = [l for l in part.splitlines() if re.match(r"\d+ +\d\d:", l)]

        def at(pat):
            for l in rows:
                if re.search(pat, l):
                    return float(l.split()[1].split(":")[2])
        t0 = at(r" accept4\(")
        steps = [("epoll_ctl", r"EPOLL_CTL_ADD, 8,"), ("epoll_pwait", r" epoll_pwait\(.*, 60000,"),
                 ("recvfrom", r" recvfrom\(.* = 91$"), ("pread64", r" pread64\("), ("writev", r" writev\(")]
        print("§14.1 (ch14-vm-nginx-trace.txt) after accept4: " + "; ".join(
            f"{n} {(at(p) - t0) * 1000:.2f} ms" for n, p in steps))
        print("§14.1 writev: 256 + 30,720 = 30,976 bytes")

    # 14.2: the accept lock, by nginx's rule
    print(f"§14.2 nginx's rule: a worker stops taking new callers while "
          f"{g(NGX_CONNECTIONS)} / 8 - free > 0, that is with fewer than "
          f"{g(NGX_CONNECTIONS // 8)} of its {g(NGX_CONNECTIONS)} connections "
          f"free; a worker without the lock waits at most {NGX_DELAY_MS} ms")

    # 14.3: one worker and two, under wrk
    if have("ch14-vm-nginx-wrk.txt"):
        t = raw("ch14-vm-nginx-wrk.txt")
        one = all_runs(t, "1 worker(s), requests a second")
        two = all_runs(t, "2 worker(s), requests a second")
        c1 = all_runs(t, "1 worker(s), CPU-seconds of all workers in 10 s")
        c2 = all_runs(t, "2 worker(s), CPU-seconds of all workers in 10 s")
        if one and two and c1 and c2:
            print(f"§14.3 (ch14-vm-nginx-wrk.txt) {g(two[0], 2)} / "
                  f"{g(one[0], 2)} = {two[0] / one[0]:.2f} times the "
                  f"requests with two workers")
            for n, r, c in ((1, one, c1), (2, two, c2)):
                print(f"§14.3 (ch14-vm-nginx-wrk.txt) {n} worker(s): "
                      f"{c[0]:.2f} CPU-s × 1,000,000 / ({g(r[0], 2)} × 10) "
                      f"= {c[0] * 1e6 / (r[0] * 10):.1f} µs of CPU a request")
        lines = [tuple(int(x) for x in m) for m in re.findall(
            r"2 worker\(s\), run \d+: .*worker 1: [\d.]+ CPU-seconds, (\d+) "
            r"of wrk's lines; worker 2: [\d.]+ CPU-seconds, (\d+) of", t)]
        if lines:
            print(f"§14.3 (ch14-vm-nginx-wrk.txt) wrk's 100 lines, worker 1 "
                  f"and worker 2, run by run: "
                  f"{'; '.join(f'{a} and {b}' for a, b in lines)}")

    # 14.4: nginx's back room
    print(f"§14.4 aio threads: {NGX_POOL} threads a worker, 1 + {NGX_POOL} = "
          f"{NGX_POOL + 1} in ps")

    # 14.5: Redis's one loop
    if have("ch14-vm-redis-trace.txt"):
        t = raw("ch14-vm-redis-trace.txt")
        m = re.search(r"read\(\d+, .*\) = (\d+)\n.*write\(\d+, \"\+OK\\r\\n\", "
                      r"(\d+)\) = \d+", t)
        if m:
            print(f"§14.5 (ch14-vm-redis-trace.txt) one SET: {m.group(1)} "
                  f"bytes in, {m.group(2)} out (+OK and \\r\\n)")
        print("§14.5 hz 10: a time event every 1,000 / 10 = 100 ms, the "
              "longest wait")

    # 14.6: io threads
    if have("ch14-vm-redis-io.txt"):
        t = raw("ch14-vm-redis-io.txt")
        for io in (1, 4):
            s = all_runs(t, f"io-threads {io}, SET")
            gt = all_runs(t, f"io-threads {io}, GET")
            c = all_runs(t, f"io-threads {io}, the main thread's CPU")
            if s and gt and c:
                secs = 1e6 / s[0] + 1e6 / gt[0]
                print(f"§14.6 (ch14-vm-redis-io.txt) io-threads {io}: "
                      f"2,000,000 requests in 1,000,000 / {g(s[0], 2)} + "
                      f"1,000,000 / {g(gt[0], 2)} = {secs:.2f} s; the main "
                      f"thread {c[0]:.2f} CPU-s, {c[0] * 1e6 / 2e6:.1f} µs a "
                      f"request")
        m = re.search(r"io-threads 4, run 1: redis-server ([\d.]+) s; "
                      r"io_thd_1 ([\d.]+) s; io_thd_2 ([\d.]+) s; io_thd_3 "
                      r"([\d.]+) s;", t)
        if m:
            v = [float(x) for x in m.groups()]
            print(f"§14.6 (ch14-vm-redis-io.txt) run 1 with io-threads 4: "
                  f"{v[0]:.2f} + {v[1]:.2f} + {v[2]:.2f} + {v[3]:.2f} = "
                  f"{sum(v):.2f} CPU-s in all")

    # 14.7: the append-only file
    if have("ch14-vm-redis-aof.txt"):
        t = raw("ch14-vm-redis-aof.txt")
        pol = {p: all_runs(t, f"appendfsync {p}, SET")
               for p in ("always", "everysec", "no")}
        for p, mine in (("always", "group"), ("everysec", "periodic")):
            if pol[p]:
                print(f"§14.7 (ch14-vm-redis-aof.txt) {p} {g(pol[p][0], 2)} "
                      f"against mela's {mine} {g(CH11[mine], 1)} "
                      f"(ch11-vm-commit.txt): {pol[p][0] / CH11[mine]:.2f} "
                      f"times")
        if pol["always"] and pol["everysec"]:
            print(f"§14.7 everysec / always: {g(pol['everysec'][0], 2)} / "
                  f"{g(pol['always'][0], 2)} = "
                  f"{pol['everysec'][0] / pol['always'][0]:.2f} times")
        a = section(t, "appendfsync always")
        n = calls(a, "fdatasync")
        if n:
            print(f"§14.7 (ch14-vm-redis-aof.txt) always: 100,000 SETs / "
                  f"{g(n)} fdatasync = {100000 / n:.1f} SETs a sync "
                  f"(100 lines)")
        e = section(t, "appendfsync everysec")
        n = calls(e, "fdatasync")
        if n:
            print(f"§14.7 (ch14-vm-redis-aof.txt) everysec: {g(n)} fdatasync "
                  f"while 100,000 SETs ran")
        if pol["everysec"]:
            print(f"§14.7 everysec, at most about a second: 1 × "
                  f"{g(pol['everysec'][0], 0)} = "
                  f"{g(pol['everysec'][0], 0)} answered SETs; chapter 11's "
                  f"periodic, 10 × 10,000 = 100,000")

    # 14.8: Netty, a lakh of phones
    if have("ch14-vm-side.txt"):
        t = raw("ch14-vm-side.txt")
        m = re.search(r"netty-epoll, run 1: The server held: (\d+) KiB before "
                      r"the first call, (\d+) KiB with 100000 quiet phones: "
                      r"(\d+) bytes a phone", t)
        if m:
            b, h, per = (int(x) for x in m.groups())
            print(f"§14.8 (ch14-vm-side.txt) Netty, run 1: ({g(h)} - {g(b)}) "
                  f"× 1,024 / 100,000 = {g((h - b) * 1024 / 100000)} bytes a "
                  f"phone (the run said {g(per)})")
        for k in ("desk", "netty-epoll", "netty-nio"):
            mem = all_runs(t, f"{k}: the server's own memory a quiet phone")
            cpu = all_runs(t, f"{k}: busy, the server's CPU")
            rate = all_runs(t, f"{k}: busy, 10000 phones, messages a second")
            if mem and cpu and rate:
                print(f"§14.8 (ch14-vm-side.txt) {k}: {g(mem[0])} bytes × "
                      f"100,000 = {mem[0] * 100000 / 1048576:,.0f} MiB; busy "
                      f"{cpu[0] / 100:.1f} cores for {g(rate[0], 1)} a "
                      f"second: {cpu[0] / 100 * 1e6 / rate[0]:.1f} µs of CPU "
                      f"a message")
        d = all_runs(t, "desk: busy, 10000 phones, messages a second")
        n = all_runs(t, "netty-epoll: busy, 10000 phones, messages a second")
        if d and n:
            print(f"§14.8 (ch14-vm-side.txt) Netty / desk, busy: "
                  f"{g(n[0], 1)} / {g(d[0], 1)} = {n[0] / d[0]:.1f} times")
    print(f"§14.8 the load tool's stack: 2,097,152 / 4,096 = "
          f"{2097152 // 4096} levels of a 4 KiB read buffer")
    print(f"§14.8 Netty 4.1's pool: a chunk of 8,192 × 2^9 = "
          f"{g(NETTY41_CHUNK)} bytes, {NETTY41_CHUNK // 1024} KiB")

    # 14.9: Kafka
    if have("ch14-vm-kafka.txt"):
        t = raw("ch14-vm-kafka.txt")
        m = re.search(r"^ +(\d+) 0+\.log$", t, re.M)
        if m:
            size = int(m.group(1))
            print(f"§14.9 (ch14-vm-kafka.txt) the log: {g(size)} bytes / "
                  f"100,000 records = {size / 100000:.1f} bytes a record of "
                  f"88")
        sends = [int(x) for x in re.findall(r"sendfile\(\d+, \d+, \[\d+\] => "
                                            r"\[\d+\], \d+\) = (\d+)", t)]
        if sends:
            print(f"§14.9 (ch14-vm-kafka.txt) the first sendfile calls: "
                  f"{' + '.join(g(s) for s in sends)} = {g(sum(sends))} bytes "
                  f"({sum(sends) / 1048576:g} MiB)")
        syncs = re.findall(r"^ +(\d+) of (\S+)$", t, re.M)
        if syncs:
            meta = sum(int(n) for n, f in syncs if "__cluster_metadata" in f)
            topic = sum(int(n) for n, f in syncs if "/notices-" in f)
            print(f"§14.9 (ch14-vm-kafka.txt) syncs while 20,000 records "
                  f"went in: {sum(int(n) for n, f in syncs)} in all, {meta} "
                  f"of the metadata log, {topic} of the topic's files")

    # 14.10: Seastar
    print(f"§14.10 a task quota of {TASK_QUOTA_MS} ms: 1,000 / "
          f"{TASK_QUOTA_MS} = {1000 / TASK_QUOTA_MS:,.0f} chances a second "
          f"to stop and look")
    print(f"§14.10 busy-polling before sleeping: {g(POLL_VM_US)} µs in a VM, "
          f"{g(POLL_METAL_US)} on bare metal, {POLL_VM_US // POLL_METAL_US} "
          f"times as long")
    print(f"§14.10 port 19042, 8 shards: a phone from port 50,003 goes to "
          f"shard 50,003 mod 8 = {50003 % 8}")
    print(f"§14.10 ScyllaDB's periodic commit log: a sync every "
          f"{g(SCYLLA_PERIOD_MS)} ms, as chapter 11's periodic mode")

    # 14.11: the loops (Figure 14.4)
    print("§14.11 loops: nginx 2 (a worker each); Redis 1 + 3 = 4 (--io-threads 4); Netty 1 + 8 × 2 = 17; "
          "Kafka 2 listeners × (1 + 3) = 8; ScyllaDB 8 (one a core, described); mela 1")

    if not answers:
        return
    print("-- answers --")
    print(f"Your turn 1: 200,000 × 1 = 200,000 answered SETs at most "
          f"(everysec); with always, 0")
    print(f"Your turn 2: 1,024 / 8 = {1024 // 8}: it stops taking new callers "
          f"with fewer than {1024 // 8} free")
    for p in range(50000, 50008):
        if p % 8 == 5:
            print(f"Your turn 3: {g(p)} mod 8 = {p % 8} "
                  f"({g(p)} - {g(p // 8 * 8)} = {p - p // 8 * 8})")


if __name__ == "__main__":
    main()
