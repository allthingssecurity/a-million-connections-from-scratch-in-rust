#!/usr/bin/env python3
"""Chapter 7, "The back room": every number the chapter works out by hand,
worked out again. Python's standard library only (3.9 or newer), so that a
bug in mela's Rust cannot both make a number and confirm it.

    python3 ch07-the-back-room/byhand.py             (from the code folder)
    python3 ch07-the-back-room/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
FNV_START = 0xcbf29ce484222325   # FNV-1a, 64 bits: the starting value
FNV_PRIME = 0x100000001b3        # and the prime
MASK = (1 << 64) - 1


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
    return tuple(float(x) for x in m.groups())


def pool_by_hand(workers, jobs, ms):
    """When each job is done: all handed over at 0 ms, taken in order by
    whichever worker is free first (pool.rs)."""
    free = [0] * workers
    done = []
    for _ in range(jobs):
        k = free.index(min(free))
        free[k] += ms
        done.append(free[k])
    return done


def fnv1a(data, rounds=1):
    h = FNV_START
    for _ in range(rounds):
        for b in data:
            h ^= b
            h = (h * FNV_PRIME) & MASK
    return h


def main():
    answers = "--answers" in sys.argv[1:]

    if have("ch06-register.txt"):
        t = raw("ch06-register.txt")
        reg = float(re.search(r"register, all runs: the median of the medians ([\d.]+)", t).group(1))
        print(f"§7 opening: chapter 6, 1,000 / {reg} = {1000 / reg:.0f} messages a second (ch06-register.txt)")
    if have("ch07-wall.txt"):
        t = raw("ch07-wall.txt")
        none, loop, back = (all_runs(t, k)[0] for k in ("none", "loop", "back-room"))
        print(f"§7 opening, §7.4: none {none} ms, the register in the loop {loop} ms, in the back room {back} ms; "
              f"the back room adds {back} - {loop} = {back - loop:.3f} ms (ch07-wall.txt)")
        lines = len(re.findall(r"^(loop|back-room), run .*lines in the register: 201$", t, re.M))
        print(f"§7.4: runs that wrote all 201 lines: {lines}")

    if have("ch07-blocks.txt"):
        t = raw("ch07-blocks.txt")
        for kind in ("fsync", "read", "hash", "lookup"):
            ms = float(re.search(kind + r": in the loop's own thread.*each took median ([\d.]+) ms", t).group(1))
            print(f"§7.1 {kind}: {ms} ms a job; 1,000 / {ms} = {1000 / ms:,.1f} a second at most (ch07-blocks.txt)")
        hr = re.search(r"hash Gudiya's photo \(30,720 bytes\) (\d+) times", t).group(1)
        print(f"§7.1 the hash: {hr} rounds over 30,720 bytes = {g(int(hr) * 30720)} bytes hashed a job")

    print("§7.1 FNV-1a of \"ghat\", one round, step by step (the test the_fingerprint_of_ghat_is_fnv_1a):")
    h = FNV_START
    for b in b"ghat":
        h ^= b
        h = (h * FNV_PRIME) & MASK
        print(f"    after {chr(b)!r} ({b}): {h:#018x}")
    assert h == fnv1a(b"ghat") == 0xc84fa572273c02df

    done = pool_by_hand(4, 12, 4)
    alone = pool_by_hand(1, 12, 4)
    print(f"§7.2 4 workers, 12 jobs of 4 ms: done at {done}; the last at {max(done)} ms; "
          f"average {sum(done) / 12:g} ms")
    print(f"§7.2 the loop alone: done at {alone}; the last at {max(alone)} ms; average {sum(alone) / 12:g} ms")
    print(f"§7.2 the test: 12 jobs of 20 ms, 4 workers: {max(pool_by_hand(4, 12, 20))} ms, "
          f"against {max(pool_by_hand(1, 12, 20))} ms alone")

    if have("ch07-wake.txt"):
        t = raw("ch07-wake.txt")
        for w in ("pipe", "user"):
            b = all_runs(t, f"{w}, from the wake to the loop")[0]
            c = all_runs(t, f"{w}, the wake call itself")[0]
            print(f"§7.3 the Mac, {w}: {b} µs from the wake to the loop, {c} µs the call (ch07-wake.txt)")
        found = len(re.findall(r"the loop found 2000 wakes$", t, re.M))
        print(f"§7.3 runs in which the loop found all 2,000 wakes: {found}")
        if have("ch07-blocks.txt"):
            ms = float(re.search(r"fsync: in the loop's own thread.*each took median ([\d.]+) ms",
                                 raw("ch07-blocks.txt")).group(1))
            u = all_runs(t, "user, from the wake to the loop")[0]
            print(f"§7.3 a wake-up beside a register line: {u} / {ms * 1000:,.0f} µs = {100 * u / (ms * 1000):.2f}%")
    if have("ch07-vm-wake.txt"):
        t = raw("ch07-vm-wake.txt")
        for w in ("pipe", "eventfd"):
            b = all_runs(t, f"{w}, from the wake to the loop")[0]
            c = all_runs(t, f"{w}, the wake call itself")[0]
            print(f"§7.3 the VM, {w}: {b} µs from the wake to the loop, {c} µs the call (ch07-vm-wake.txt)")

    if have("ch07-mix.txt"):
        t = raw("ch07-mix.txt")
        for mode in ("loop", "back-room"):
            p = all_runs(t, f"{mode}, a ping back in (median)")[0]
            n = all_runs(t, f"{mode}, pings")[0]
            d = all_runs(t, f"{mode}, desk messages")[0]
            print(f"§7.4 {mode}: the ghat's message back in {p} ms, {n:,} a second; the desk {d} lines a second "
                  f"(ch07-mix.txt)")
        print(f"§7.4 eight register lines ahead of the ghat's message, about 3.5 ms each: 8 × 3.5 = {8 * 3.5:g} ms")
        for mode in ("loop", "back-room"):
            meds = sorted(float(x) for x in re.findall(
                r"^" + mode + r", run \d+: the desk: .*?each back in: median ([\d.]+) ms", t, re.M))
            print(f"§7.4, §7.9 {mode}: a desk line's receipt, the runs' medians {meds}: the middle one {meds[len(meds) // 2]} ms")
        m = re.findall(r"back room: \d+ jobs waiting, \d+ being done, (\d+) done in all .*; (\d+) wake-ups", t)[-1]
        print(f"§7.3 the last run's last report: {int(m[0]):,} jobs done, {int(m[1]):,} wake-ups from the back room: "
              f"{int(m[0]) - int(m[1])} results found the loop already woken")

    if have("ch07-sweep.txt"):
        t = raw("ch07-sweep.txt")
        for k in ("hash", "fsync"):
            one = all_runs(t, f"{k}, workers 1, jobs")[0]
            for n in (1, 2, 4, 8, 16):
                r = all_runs(t, f"{k}, workers {n}, jobs")[0]
                e = all_runs(t, f"{k}, workers {n}, each job took (median)")[0]
                print(f"§7.5 the Mac, {k}, workers {n:2}: {r:,} a second, {r / one:.2f} times 1 worker; "
                      f"each took {e} ms (ch07-sweep.txt)")
            e1 = all_runs(t, f"{k}, workers 1, each job took (median)")[0]
            print(f"§7.5 {k}: one at a time, 1,000 / {e1} = {1000 / e1:,.1f} a second")
    if have("ch07-vm-sweep.txt"):
        t = raw("ch07-vm-sweep.txt")
        for k in ("hash", "fsync"):
            for n in (1, 2, 4, 8, 16):
                r = all_runs(t, f"{k}, workers {n}, jobs")[0]
                print(f"§7.5 the VM, {k}, {n:2} workers: {r:,} a second (ch07-vm-sweep.txt)")

    for name in ("ch07-karan.txt", "ch07-vm-karan.txt"):
        if not have(name):
            continue
        t = raw(name)
        for m in re.finditer(r"hash: (\d+ workers|a thread per job), waking .*each took median ([\d.]+) ms .*; "
                             r"(\d+) in ([\d.]+) ms.*\n.*threads at the most: (\d+) .*?(\d+) KiB before, "
                             r"(\d+) KiB at the most", t):
            who, each, n, total, th, r0, r1 = m.groups()
            print(f"§7.6 {who}, {int(n):,} jobs: each {each} ms, all in {total} ms; threads at the most {th}, "
                  f"resident {r0} to {r1} KiB, {int(r1) - int(r0):,} KiB more ({name})")
    if have("ch07-karan.txt"):
        t = raw("ch07-karan.txt")
        for m in re.finditer(r"fsync: (\d+ workers|a thread per job), waking .*each took median ([\d.]+) ms .*; "
                             r"(\d+) in ([\d.]+) ms.*\n.*threads at the most: (\d+) .*?(\d+) KiB at the most\n"
                             r"real ([\d.]+)\nuser ([\d.]+)\nsys ([\d.]+)", t):
            who, each, n, total, th, r1, real, user, sys_ = m.groups()
            print(f"§7.6 the Mac, register lines, {who}: each {each} ms, {int(n):,} in {real} s, threads at the most "
                  f"{int(th):,}, {int(r1):,} KiB; kernel CPU {sys_} s / {real} s = {float(sys_) / float(real):.2f} "
                  f"cores (ch07-karan.txt)")
    if have("ch07-vm-karan.txt"):
        t = raw("ch07-vm-karan.txt")
        each = dict(re.findall(r"hash: (8 workers|a thread per job), waking .*each took median ([\d.]+) ms .*; "
                               r"40000 in", t))
        rss = dict(re.findall(r"hash: (8 workers|a thread per job), waking .*; 40000 in .*\n.*?(\d+) KiB at the most",
                              t))
        if len(each) == 2 and len(rss) == 2:
            a, b = float(each["a thread per job"]), float(each["8 workers"])
            print(f"§7.6 the VM, 40,000 hashes: each {a} / {b} = {a / b:.0f} times as long with a thread each; memory "
                  f"{int(rss['a thread per job']):,} / {int(rss['8 workers']):,} = "
                  f"{int(rss['a thread per job']) / int(rss['8 workers']):.1f} times")
        m = re.search(r"max user processes = (\d+)", t)
        th = re.search(r"40000 jobs, each.*\n.*a thread per job.*\n.*threads at the most: (\d+)", t)
        if m and th:
            print(f"§7.6 the VM: {int(th.group(1)):,} threads at once of {int(m.group(1)):,} allowed for one user: "
                  f"{100 * int(th.group(1)) / int(m.group(1)):.1f}%")
        m = re.search(r"vm.max_map_count = (\d+)", t)
        if m:
            print(f"§7.6 the VM: vm.max_map_count {int(m.group(1)):,}; a thread's stack and its guard are 2 areas: "
                  f"{int(m.group(1)):,} / 2 = {int(m.group(1)) // 2:,} threads at most (ch07-vm-karan.txt)")

    if have("ch07-vm-trace.txt"):
        t = raw("ch07-vm-trace.txt").split("## --wake pipe")[0]
        def at(pat):
            hms = re.search(r"^\w+ +(\d+):(\d+):([\d.]+) " + pat, t, re.M).groups()
            return int(hms[0]) * 3600 + int(hms[1]) * 60 + float(hms[2])
        got, back = at(r'recvfrom\(8, "\\0'), at(r"sendto\(8")
        fs = at(r"fsync\(5\)")
        after = at(r'write\(7, ')
        print(f"§7.8 the VM, under strace: arrival to receipt {back - got:.6f} s; fsync to the worker's next call "
              f"{(after - fs) * 1000:.3f} ms (ch07-vm-trace.txt)")

    if have("ch07-full.txt"):
        t = raw("ch07-full.txt")
        print("§7.7 one photo every 1 ms, about 5 ms a photo: 5 times as many arrive as leave")

    if answers:
        your_turn()


def your_turn():
    print("-- answers --")
    done = pool_by_hand(3, 7, 10)
    print(f"1. 3 workers, 7 jobs of 10 ms: done at {done} ms; the last at {max(done)} ms "
          f"(3 rounds: 7 / 3 rounded up); the loop alone: {7 * 10} ms")
    print(f"2. in the loop: 1,000 / 2 = {1000 // 2} messages a second at most, and an empty message waits behind "
          f"the lines ahead of it; with 4 workers and a disk that does one write at a time: still about "
          f"{1000 // 2} lines a second, and the empty message is answered at once, without waiting for the disk")
    print("3. with 2 workers: worker 1 takes the photo, worker 2 the three announcements one after another; the "
          "announcements finish at about 0.01, 0.02 and 0.03 ms, the photo at about 5 ms; the replies leave in the "
          "order sent: the photo, then the three announcements, all after about 5 ms")


main()
