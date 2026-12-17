#!/usr/bin/env python3
"""Chapter 16, "A million": every number the chapter works out by hand,
worked out again. Python's standard library only (3.9 or newer), so that a
bug in mela's Rust cannot both make a number and confirm it.

    python3 ch16-a-million/byhand.py             (from the code folder)
    python3 ch16-a-million/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
MILLION = 1_000_000
RUNS_DB = 3  # the busy database runs
ADDRESSES = 64  # 127.1.0.1 to 127.1.0.64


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


def slab_parts(text):
    """slabtop's ten biggest caches with a million lines up, in bytes for
    each of the 2,000,000 socket ends: (name, bytes)."""
    rows = re.findall(r"^\s*\d+\s+\d+\s+\d+%\s+[\d.]+K\s+\d+\s+\d+\s+"
                      r"(\d+)K\s+(\S+)\s*$", text, re.M)
    return [(name, int(kib) * 1024 / (2 * MILLION)) for kib, name in rows]


def memory_parts(text):
    """The parts Figure 16.2 draws: (label, bytes) for one socket end."""
    p = dict(slab_parts(text))
    parts = [("TCP's record of the line", p["TCP"]),
             ("the socket's inode", p["sock_inode_cache"]),
             ("the file and its name", p["filp"] + p["dentry"]),
             ("the epoll entry", p["eventpoll_epi"] + p["ep_head"])]
    rest = sum(p.values()) - sum(b for _, b in parts)
    return parts + [("smaller pieces", rest)]


def fanout_numbers(text):
    """The publish whose last phone is the median of the runs, at Ubuntu's
    tcp_mem (the first part of ch16-vm-fanout.txt): its first, median and
    last phone, every 100,000th, and the PING phone's longest wait (ms)."""
    first_part = text.split("== tcp_mem")[1]
    med = float(re.search(r"the last phone, all runs: the median of the runs "
                          r"([\d.]+) ms", first_part).group(1))
    for m in re.finditer(r"publish (\d+): .*the first after ([\d.]+) ms, the "
                         r"median phone after ([\d.]+) ms, the last after "
                         r"([\d.]+) ms", first_part):
        if float(m.group(4)) == med:
            k = m.group(1)
            lakhs = re.search(r"publish " + k + r": every 100000th phone had "
                              r"it after \(ms\): ([\d. ]+)", first_part)
            ping = re.search(r"PING .* the longest ([\d.]+) ms", first_part)
            return {"publish": int(k), "first": float(m.group(2)),
                    "median": float(m.group(3)), "last": float(m.group(4)),
                    "lakhs": [float(x) for x in lakhs.group(1).split()],
                    "ping": float(ping.group(1))}
    return None


def ports(low, high):
    """How many ports a range holds: one more than the difference."""
    return high - low + 1


def odd(low, high):
    """How many odd numbers from low to high."""
    return (high + 1) // 2 - low // 2


def little(rate, seconds):
    """Little's rule: in flight = rate × time."""
    return rate * seconds


def main():
    answers = "--answers" in sys.argv[1:]

    # §16.2: open files.
    if have("ch16-vm-files.txt"):
        m = re.search(r"count: (\d+) phones connected", raw("ch16-vm-files.txt"))
        n = int(m.group(1))
        print(f"§16.2 the tool at 1,024 open files (ch16-vm-files.txt): {g(n)} "
              f"phones + {1024 - n} of its own = 1,024")
    # §16.3: ports.
    u = ports(32768, 60999)
    print(f"§16.3 Ubuntu's range 32,768 to 60,999: 60,999 − 32,768 + 1 = "
          f"{g(u)} ports, so {g(u)} lines from one address to one port")
    print(f"§16.3 a million from one address: {g(MILLION)} / {g(u)} = "
          f"{MILLION / u:.1f} addresses, so at least {-(-MILLION // u)}")
    print(f"§16.3 {ADDRESSES} addresses × {g(u)} = {g(ADDRESSES * u)} "
          f"lines")

    if have("ch16-vm-files-hard.txt"):
        m = re.search(r"count: (\d+) phones connected",
                      raw("ch16-vm-files-hard.txt"))
        n = int(m.group(1))
        print(f"§16.4 the tool at its hard limit (ch16-vm-files-hard.txt): "
              f"{g(n)} phones + {524288 - n} of its own = 524,288")

    # §16.4: the odd ports first.
    o = odd(32768, 60999)
    print(f"§16.4 the odd ones of 32,768 to 60,999: {g(o)} (half of "
          f"{g(u)}); {ADDRESSES} × {g(o)} = {g(ADDRESSES * o)}: past that, "
          f"every call walks all the odd ports of its address first")
    w = ports(1024, 65535)
    wo = odd(1024, 65535)
    print(f"§16.4 the wide range 1,024 to 65,535: {g(w)} ports, {g(wo)} odd; "
          f"{ADDRESSES} × {g(wo)} = {g(ADDRESSES * wo)}, more than a million")

    # §16.5: the listen backlog.
    if have("ch16-vm-queue.txt"):
        t = raw("ch16-vm-queue.txt")
        for way in ("asked", "raised"):
            d = all_runs(t, f"{way}, calls dropped")
            if d:
                print(f"§16.5 {way} (ch16-vm-queue.txt): {g(d[0])} calls "
                      f"dropped / 4 threads = {g(d[0] / 4)} s of waiting")
        m = re.search(r"rust, run 1: .*?at (\d+) connections.*?"
                      r"TcpExtListenOverflows\): (\d+)", t)
        if m:
            print(f"§16.5 rust: {g(int(m.group(2)))} dropped / 4 threads = "
                  f"{g(int(m.group(2)) / 4)} s of waiting")
        a = all_runs(t, "asked, every phone connected in")
        r = all_runs(t, "raised, every phone connected in")
        if a and r:
            print(f"§16.5 asked against raised (ch16-vm-queue.txt): "
                  f"{a[0]:.1f} − {r[0]:.1f} = {a[0] - r[0]:.1f} s")

    # §16.6: the million, held.
    if have("ch16-vm-million.txt"):
        t = raw("ch16-vm-million.txt")
        per = all_runs(t, "the kernel's slab, a connection (both ends)")
        srv = all_runs(t, "the server's own memory, a phone")
        secs = all_runs(t, "every phone connected in")
        if per:
            print(f"§16.6 the kernel, both ends of a line (ch16-vm-million."
                  f"txt): {g(per[0])} bytes; one end: {g(per[0] / 2)} bytes; "
                  f"a million server ends: {g(per[0] / 2 * MILLION / 2**30, 2)}"
                  f" GiB; both ends of a million lines: "
                  f"{g(per[0] * MILLION / 2**30, 2)} GiB")
        start = re.search(r"run 1, before: .*Slab (\d+) kB", t)
        up = re.search(r"run 1, every line up: .*Slab (\d+) kB", t)
        if start and up:
            grew = int(up.group(1)) - int(start.group(1))
            print(f"§16.6 run 1: Slab grew {g(int(up.group(1)))} − "
                  f"{g(int(start.group(1)))} = {g(grew)} kB; × 1,024 / "
                  f"1,000,000 = {g(grew * 1024 / MILLION)} bytes a line, "
                  f"{g(grew * 1024 / MILLION / 2)} an end")
        if slab_parts(t):
            parts = memory_parts(t)
            print("§16.6 slabtop, one socket end (of 2,000,000): "
                  + "; ".join(f"{n} {g(b)}" for n, b in parts)
                  + f"; in all {g(sum(b for _, b in parts))} bytes")
        if srv:
            print(f"§16.6 mela's own memory: {g(srv[0])} bytes a phone × "
                  f"{g(MILLION)} = {g(srv[0] * MILLION / 2**20, 1)} MiB")
        if secs:
            print(f"§16.6 a million in {secs[0]} s: {g(MILLION / secs[0])} "
                  f"calls a second")

    # §16.7: every runtime. First the two the kernel stopped at a million
    # (the kernel's own message, quoted in warstories-ch16.md).
    if have("warstories-ch16.md"):
        rss = re.findall(r"\((python3|beam\.smp)\) total-vm:\d+kB,\s+anon-rss:"
                         r"(\d+)kB", raw("warstories-ch16.md"))
        for who, kb in rss:
            print(f"§16.7 (warstories-ch16.md) {who}, stopped by the kernel: "
                  f"anon-rss {g(int(kb))} kB = {int(kb) / 2**20:.2f} GiB")
    if have("ch16-vm-runtimes.txt"):
        t = raw("ch16-vm-runtimes.txt")
        for name in re.findall(r"^== ([\w-]+):", t, re.M):
            held = re.search(rf"^{name}: Chetan's count: (\d+) phones connected"
                             rf".*all in ([\d.]+) s", t, re.M)
            mem = re.search(rf"^{name}: The server held: .*: (-?\d+) bytes a "
                            rf"phone; (\d+) threads?", t, re.M)
            low = re.search(rf"^{name}: the kernel: .*lowest MemAvailable "
                            rf"(\d+) kB", t, re.M)
            if held and mem and low:
                print(f"§16.7 {name}: {g(int(held.group(1)))} phones in "
                      f"{float(held.group(2)):.1f} s; {g(int(mem.group(1)))} "
                      f"bytes a phone, {mem.group(2)} threads; the VM's free "
                      f"memory at the lowest {g(int(low.group(1)))} kB = "
                      f"{int(low.group(1)) / 2**20:.1f} GiB")

    # §16.8: the photo to a million.
    photo = 30_765
    print(f"§16.8 the photo's message, {g(photo)} bytes, to a million "
          f"phones: {g(photo * MILLION / 1e9, 1)} GB through the loop")
    if have("ch16-vm-fanout.txt"):
        p = fanout_numbers(raw("ch16-vm-fanout.txt"))
        v = p["lakhs"]
        steps = [b - a for a, b in zip([0] + v, v)]
        print(f"§16.8 publish {p['publish']} (ch16-vm-fanout.txt): the first "
              f"phone {g(p['first'], 1)} ms, the median {g(p['median'])} ms, "
              f"the last {g(p['last'])} ms")
        print("§16.8 each lakh of phones took (ms): "
              + ", ".join(g(x) for x in steps)
              + f"; on average {g(p['last'] / 10)} ms a lakh, "
              f"{g(p['last'] * 1000 / MILLION, 1)} µs a phone")
        print(f"§16.8 {g(photo * MILLION / 1e9, 1)} GB in "
              f"{g(p['last'] / 1000, 1)} s: "
              f"{g(photo * MILLION / (p['last'] / 1000) / 2**30, 2)} GiB a "
              f"second through one loop")
        print(f"§16.8 chapter 10's lakh, last phone 1,254 ms; ten lakh at "
              f"that pace: 12,540 ms; measured {g(p['last'])} ms")
        hwm = re.search(r"VmHWM (\d+) kB", raw("ch16-vm-fanout.txt"))
        print(f"§16.8 the broker held {g(int(hwm.group(1)))} KiB: "
              f"{g(int(hwm.group(1)) * 1024 / MILLION)} bytes a phone")
        pages = re.search(r"the most seen: (\d+)", raw("ch16-vm-fanout.txt"))
        print(f"§16.8 TCP's buffers at the most: {g(int(pages.group(1)))} "
              f"pages × 4,096 = "
              f"{g(int(pages.group(1)) * 4096 / 2**30, 2)} GiB; tcp_mem's "
              f"max 379,188 pages = {g(379188 * 4096 / 2**30, 2)} GiB")

    # §16.9: Little's rule, the tiny numbers.
    print(f"§16.9 2 families a minute at the counter, each 3 minutes: in "
          f"flight = 2 × 3 = {little(2, 3)}; backwards: 6 / 2 = 3 minutes")
    print(f"§16.9 a million phones, one question every 30 s: "
          f"{g(MILLION)} / 30 = {g(MILLION / 30, 1)} a second; every 10 s: "
          f"{g(MILLION / 10)} a second; every second: {g(MILLION)} a second")

    # §16.10 to §16.12: the database.
    if have("ch16-vm-db.txt"):
        t = raw("ch16-vm-db.txt")
        for spec in ("every 30000", "every 10000", "every 1000"):
            part = t.split(f"== --{spec} ")[1].split("\n== ")[0]
            r = float(re.search(r"answered \(([\d.]+) a second\)", part)
                      .group(1))
            avg = re.search(r"each answered in: .*; average ([\d.]+) ms", part)
            if avg:
                w = float(avg.group(1))
                sec = "16.12" if spec == "every 1000" else "16.10"
                print(f"§{sec} --{spec} (ch16-vm-db.txt): in flight = "
                      f"{g(r, 1)} a second × {w} ms = "
                      f"{little(r, w / 1000):,.1f} questions")
        rate = all_runs(t, "busy, from second 30, answered a second")
        w = all_runs(t, "busy, from second 30, the average wait")
        inside = all_runs(t, "busy, from second 30, rate x average wait")
        if rate and w and inside:
            print(f"§16.11 before the run: 1,000,000 / 100,000 = 10 s at the "
                  f"most; full loops 100,000 / 0.58 = {g(100_000 / 0.58)} a "
                  f"second, 1,000,000 / {g(100_000 / 0.58)} = "
                  f"{MILLION / (100_000 / 0.58):.1f} s at the least")
            print(f"§16.11 busy, from second 30 (ch16-vm-db.txt, the median of "
                  f"{RUNS_DB} runs): time = 1,000,000 / {g(rate[0], 1)} = "
                  f"{MILLION / rate[0]:.2f} s; measured average {w[0]:.2f} s")
            print(f"§16.11 rate × average, each run: from {g(inside[1])} to "
                  f"{g(inside[2])}, the median {g(inside[0])}; on their way: "
                  f"{g(MILLION - inside[0])}")
        part = t.split("== --every 1000 ")[1].split("\n== ")[0]
        r = float(re.search(r"answered \(([\d.]+) a second\)", part).group(1))
        late = int(re.search(r"(\d+) late", part).group(1))
        asked = sum(int(x) for x in re.search(
            r"(\d+) inserts and (\d+) point reads", part).groups())
        print(f"§16.12 every second: {g(MILLION * 20)} turns in 20 s; asked "
              f"{g(asked)}, late {g(late)}, together {g(asked + late)}; "
              f"1,000,000 / {g(r, 1)} = {MILLION / r:.1f} times what was "
              f"answered")

    if answers:
        print("-- answers --")
        need = -(-2 * MILLION // o)
        print(f"1. two million phones, Ubuntu's range, odd ports only: "
              f"2,000,000 / {g(o)} = {2 * MILLION / o:.1f}, so {need} "
              f"addresses")
        print(f"2. 50,000 questions a second, each answered in 2 ms: "
              f"in flight = 50,000 × 0.002 = {little(50_000, 0.002):g}")
        print(f"3. 300,000 phones always asking, 120,000 answered a second: "
              f"time = in flight / rate = 300,000 / 120,000 = "
              f"{300_000 / 120_000:g} s on average")


if __name__ == "__main__":
    main()
