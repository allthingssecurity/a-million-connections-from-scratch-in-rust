#!/usr/bin/env python3
"""Chapter 2, "Don't wait": every number the chapter works out by hand,
worked out again. Python's standard library only (3.9 or newer), so that a
bug in mela's Rust cannot both make a number and confirm it.

    python3 ch02-dont-wait/byhand.py             (from the code folder)
    python3 ch02-dont-wait/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import statistics
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
MILLION = 1000000


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


RUN = re.compile(
    r"(\d+) phones up in ([\d.]+) s; threads (\d+); resident (\d+) KiB; "
    r"a second: (\d+) turns, (\d+) calls, (\d+) not now; CPU ([\d.]+)%; "
    r"the desk: median ([\d.]+) ms, lowest ([\d.]+) ms, highest ([\d.]+) ms; "
    r"top: SYSBSD (\d+)\+?, TIME ([\d:.]+), then CPU ([\d.]+)%, "
    r"SYSBSD (\d+)\+?, TIME ([\d:.]+)")


def secs(t):
    """top's TIME, "00:03.56" (minutes:seconds), in seconds."""
    m, s = t.split(":")
    return int(m) * 60 + float(s)


def parse(line):
    m = RUN.search(line)
    v = m.groups()
    return {"phones": int(v[0]), "up": float(v[1]), "threads": int(v[2]),
            "rss": int(v[3]), "turns": int(v[4]), "calls": int(v[5]),
            "not_now": int(v[6]), "cpu": float(v[7]), "desk": float(v[8]),
            "desk_low": float(v[9]), "desk_high": float(v[10]),
            "top_calls": int(v[14]) - int(v[11]),
            "top_cpu_s": secs(v[15]) - secs(v[12])}


def runs(name, prefix):
    return [parse(l) for l in raw(name).splitlines() if l.startswith(prefix)]


def med(rs, key):
    return statistics.median(r[key] for r in rs)


def spread(what, rs, key, unit, d=0):
    vs = sorted(r[key] for r in rs)
    m = statistics.median(vs)
    print(f"{what}: runs {', '.join(g(v, d) for v in vs)} {unit}; "
          f"median {g(m, d)}, lowest {g(vs[0], d)}, highest {g(vs[-1], d)}")
    return m


def main():
    answers = "--answers" in sys.argv[1:]

    # 2.3: one phone in slow motion
    name = "ch02-slow.txt"
    t = raw(name)
    q = [tuple(int(x) for x in m) for m in
         re.findall(r"turns (\d+) to (\d+): (\d+) calls", t)]
    times = [float(x) for x in re.findall(r"mela echo: ([\d.]+) s: turns", t)]
    first, last, calls = q[-1]
    turns = last - first + 1
    print(f"§2.3 a small stretch first: turns 3 to 5 are {5 - 3 + 1}: "
          f"5 − 3 + 1 = {5 - 3 + 1} turns")
    print(f"§2.3 {name}: the last quiet stretch, turns {g(first)} to "
          f"{g(last)}: {g(last)} − {g(first)} + 1 = {g(turns)} turns")
    print(f"§2.3 each quiet turn asks accept and phone 1: {g(turns)} × 2 = "
          f"{g(turns * 2)} calls (the log says {g(calls)})")
    desk_gone = float(re.search(
        r"mela echo: ([\d.]+) s: turn \d+: read phone 2 -> 0", t).group(1))
    span = times[-1] - desk_gone
    print(f"§2.3 from the desk's hang-up at {desk_gone:.3f} s to the next "
          f"line at {times[-1]:.3f} s: {span:.3f} s")
    a = float(re.search(r"the desk\n.*\n.*sent 88 bytes at ([\d.]+) ms", t)
              .group(1))
    b = float(re.search(r"the desk\n.*\n.*\n.*came back at ([\d.]+) ms", t)
              .group(1))
    print(f"§2.3 the desk's line came back {b} − {a} = {b - a:.1f} ms after "
          f"it was sent, while ghat 3 held the line")

    # 2.4: many phones, one thread
    r1 = runs("ch02-many-1000.txt", "run ")
    r10 = runs("ch02-many-10000.txt", "run ")
    up1 = spread("§2.4 ch02-many-1000.txt, all 1,000 up in", r1, "up",
                 "s", 3)
    up10 = spread("§2.4 ch02-many-10000.txt, all 10,000 up in", r10,
                  "up", "s", 3)
    rss10 = spread("§2.4 ch02-many-10000.txt, memory with 10,000 phones",
                   r10, "rss", "KiB")
    rss1 = med(r1, "rss")
    print(f"§2.4 ch02-many-1000.txt, memory with 1,000 phones: median "
          f"{g(rss1)} KiB")
    idle = raw("ch02-idle.txt")
    rss0 = int(re.search(r"resident (\d+) KiB", idle).group(1))
    added = rss10 - rss0
    per = added * 1024 / 10000
    print(f"§2.4 ch02-idle.txt starts at {g(rss0)} KiB: the phones brought "
          f"{g(rss10)} − {g(rss0)} = {g(added)} KiB; {g(added)} × 1,024 = "
          f"{g(added * 1024)} bytes; {g(added * 1024)} / 10,000 = "
          f"{per:.1f} bytes a phone")
    room = [4]
    while room[-1] < 10000:
        room.append(room[-1] * 2)
    print(f"§2.4 the list's room, doubling from 4: "
          f"{', '.join(g(r) for r in room)}: the first past 10,000 is "
          f"{g(room[-1])}")
    print(f"§2.4 the list of phones: 16 × {g(room[-1])} = "
          f"{g(16 * room[-1])} bytes; {g(16 * room[-1])} / 1,024 = "
          f"{16 * room[-1] // 1024} KiB")
    print(f"§2.4 (box) a Phone: 4 + 8 = 12 bytes, and 4 empty: 4 + 8 + 4 = "
          f"{4 + 8 + 4} bytes")
    print(f"§2.4 a thread per phone, 18.48 KiB (ch01-threads-10000.txt): "
          f"18.48 × 1,024 = {18.48 * 1024:,.0f} bytes, against "
          f"{per:.0f} here")
    ch01 = 186864
    print(f"§2.4 a thread per phone held {g(ch01)} KiB at 10,000 "
          f"(ch01-threads-10000.txt): {g(ch01)} / {g(rss10)} = "
          f"{ch01 / rss10:.0f} times as much")
    print(f"§2.4 time to bring 10,000 up: {up10:.3f} / {up1:.3f} = "
          f"{up10 / up1:.0f} times 1,000's, for 10 times the phones")
    c10 = med(r10, "calls")
    call10 = round(1e6 / c10, 3)
    print(f"§2.4 (box) one call at 10,000 phones: 1 s / {g(c10)} = "
          f"{call10:.3f} µs")
    print(f"§2.4 (box) 1 to 4 in pairs: (1 + 4) + (2 + 3) = 2 × 5 = "
          f"{(1 + 4) + (2 + 3)} (and 1 + 2 + 3 + 4 = {1 + 2 + 3 + 4})")
    tri = 10000 * 10001 // 2
    assert tri == sum(range(1, 10001))
    pencil_us = 1.5 * call10 * tri
    print(f"§2.4 (box) 1 to 10,000 in pairs: 5,000 pairs of 10,001: "
          f"10,000 × 10,001 / 2 = {g(tri)}")
    print(f"§2.4 (box) 1.5 × {call10:.3f} µs × {g(tri)} = "
          f"{pencil_us / 1e6:.1f} million µs = {pencil_us / 1e6:.1f} s "
          f"(measured {up10:.3f} s)")

    # 2.5: a core for nobody
    rep = [tuple(float(x) for x in m) for m in re.findall(
        r"a second: (\d+) turns, (\d+) calls, (\d+) \"not now\"; "
        r"CPU ([\d.]+)%", idle)]
    c0 = statistics.median(r[1] for r in rep)
    cpu0 = statistics.median(r[3] for r in rep)
    print(f"§2.5 ch02-idle.txt, nobody calling, {len(rep)} report lines: "
          f"median {g(c0)} calls a second, every one \"not now\"; "
          f"CPU {cpu0:.1f}%")
    print(f"§2.5 tiny numbers: 4 calls a second, 1 / 4 = {1 / 4:.2f} s each")
    print(f"§2.5 one call: 1 s / {g(c0)} = 1,000,000 µs / {g(c0)} = "
          f"{1e6 / c0:.3f} µs")
    tops = re.findall(r"^\s*\d+\s+([\d.]+)\s+(\d+)\+?\s+([\d:.]+)", idle,
                      re.M)
    dc = int(tops[2][1]) - int(tops[1][1])
    dt = secs(tops[2][2]) - secs(tops[1][2])
    print(f"§2.5 top, samples 2 and 3: {g(int(tops[2][1]))} − "
          f"{g(int(tops[1][1]))} = {g(dc)} system calls; "
          f"{secs(tops[2][2]):.2f} − {secs(tops[1][2]):.2f} = {dt:.2f} s "
          f"of CPU time")
    print(f"§2.5 top: {g(dc)} / {dt:.2f} = {g(dc / dt)} system calls a "
          f"second of CPU; mela counted {g(c0)}: {g(dc / dt)} − {g(c0)} = "
          f"{g(round(dc / dt) - c0)} apart, "
          f"{100 * (round(dc / dt) - c0) / c0:.2f} in every 100")
    print(f"§2.5 a day: 24 × 60 × 60 = {24 * 60 * 60:,} seconds")
    for n, rs in ((1000, r1), (10000, r10)):
        c = med(rs, "calls")
        tn = med(rs, "turns")
        cpu = med(rs, "cpu")
        print(f"§2.5 ch02-many-{n}.txt, {g(n)} phones held: median "
              f"{g(c)} calls and {g(tn)} turns a second, CPU {cpu:.1f}%")
        print(f"§2.5 calls a turn at {g(n)} phones: {g(c)} / {g(tn)} = "
              f"{g(c / tn)}")
        print(f"§2.5 each of the {g(n)} phones was asked {g(tn)} times a "
              f"second; one turn took 1,000 ms / {g(tn)} = "
              f"{1000 / tn:.3f} ms = {1e6 / tn:,.0f} µs")
        print(f"§2.5 one call at {g(n)} phones: 1 s / {g(c)} = "
              f"{1e6 / c:.3f} µs")
        tc = statistics.median(r["top_calls"] / r["top_cpu_s"] for r in rs)
        print(f"§2.5 top at {g(n)} phones, median of the runs: {g(tc)} "
              f"system calls a second of CPU")
        print(f"§2.5 in a day at {g(n)} phones: {g(c)} × 86,400 = "
              f"{g(c * 86400)} \"not now\"")
    d1 = med(r1, "desk")
    d10 = med(r10, "desk")
    t10 = 1000 / med(r10, "turns")
    print(f"§2.5 the ferry every 10 minutes: waits 0 to 10, on average "
          f"10 / 2 = {10 / 2:.0f} minutes")
    print(f"§2.5 the desk's line, median of the runs' medians: {d1:.3f} ms "
          f"at 1,000 phones, {d10:.3f} ms at 10,000; half a turn at 10,000 "
          f"is {t10:.3f} / 2 = {t10 / 2:.3f} ms")

    # 2.6: Karan's sleep
    sl = {}
    for ms in (0, 1, 10):
        sl[ms] = runs("ch02-sleep.txt", f"sleep {ms} ms, run ")
    print("§2.6 ch02-sleep.txt, 1,000 phones held, medians of 5 runs:")
    for ms, rs in sl.items():
        print(f"§2.6 sleep {ms} ms: CPU {med(rs, 'cpu'):.1f}%, "
              f"{g(med(rs, 'calls'))} calls a second, {g(med(rs, 'turns'))} "
              f"turns a second; the desk's line: median {med(rs, 'desk'):.3f}"
              f" ms, highest {med(rs, 'desk_high'):.3f} ms; Chetan's 1,000 "
              f"up in {med(rs, 'up'):.3f} s")
    for ms, rs in sl.items():
        print(f"§2.6 sleep {ms} ms: a turn is 1,001 calls at 1,000 phones: "
              f"{g(med(rs, 'calls'))} / 1,001 = "
              f"{g(round(med(rs, 'calls') / 1001))} turns a second "
              f"(measured {g(med(rs, 'turns'))})")
    turn0 = round(1000 / med(sl[0], "turns"), 3)
    print(f"§2.6 one turn at 1,000 phones with no sleep: 1,000 ms / "
          f"{g(med(sl[0], 'turns'))} = {turn0:.3f} ms")
    print(f"§2.6 tiny numbers: busy 1 minute in every 4: 1 / 4 = "
          f"{1 / 4:.2f}, and {1 / 4:.2f} × 100 = {100 / 4:.0f}%")
    for ms in (1, 10):
        rs = sl[ms]
        cyc = round(1000 / med(rs, "turns"), 2)
        print(f"§2.6 sleep {ms} ms: a turn and a sleep take 1,000 ms / "
              f"{g(med(rs, 'turns'))} = {cyc:.2f} ms; a line that arrives at"
              f" a random moment waits about half: {cyc:.2f} / 2 = "
              f"{cyc / 2:.2f} ms "
              f"(measured median {med(rs, 'desk'):.3f} ms), at most about "
              f"{cyc:.2f} ms (measured highest {med(rs, 'desk_high'):.3f} ms)")
        share = round(turn0 / cyc, 3)
        print(f"§2.6 sleep {ms} ms: busy {turn0:.3f} ms of every {cyc:.2f} "
              f"ms: {turn0:.3f} / {cyc:.2f} = {share:.3f}, and {share:.3f} "
              f"× 100 = {100 * share:.1f}% of one core (measured "
              f"{med(rs, 'cpu'):.1f}%)")
        print(f"§2.6 sleep {ms} ms: Chetan's phones each wait about one "
              f"turn and sleep: 1,000 × {cyc:.2f} ms = {g(1000 * cyc)} ms "
              f"= {cyc:.2f} s (measured "
              f"{med(sl[ms], 'up'):.3f} s)")

    # 2.7: a million phones, by pencil
    c10 = med(r10, "calls")
    call_us = round(1e6 / c10, 3)
    turn_s = MILLION * call_us / 1e6
    print(f"§2.7 one call at 10,000 phones: {call_us:.3f} µs; a turn over "
          f"a million: 1,000,000 × {call_us:.3f} µs = {g(MILLION * call_us)}"
          f" µs; {g(MILLION * call_us)} / 1,000,000 = {turn_s:.3f} s")
    print(f"§2.7 turns a second: 1 / {turn_s:.3f} = {1 / turn_s:.1f}; a "
          f"line waits half a turn on average, {turn_s:.3f} / 2 = "
          f"{turn_s / 2:.3f} s, and up to {turn_s:.3f} s")
    print("§2.7 tiny numbers: 3 minutes of work as 3 in every 100: a "
          f"cycle of 3 × 100 / 3 = {3 * 100 // 3} minutes")
    cyc = round(turn_s * 100 / 3, 1)
    print(f"§2.7 to bring the core down to 3%, a turn of {turn_s:.3f} s "
          f"needs a cycle of {turn_s:.3f} × 100 / 3 = {cyc:.1f} s: a line "
          f"would wait {cyc:.1f} / 2 = {cyc / 2:.1f} s on average")

    if answers:
        print("-- answers --")
        print(f"§2.8 1. {g(c10)} calls a second × 3,600 seconds in an hour "
              f"= {c10 * 3600:,.0f} calls, about "
              f"{c10 * 3600 / 1e9:.1f} billion; all of them said \"not "
              f"now\", because every phone was silent")
        cyc = 100 + turn0
        print(f"§2.8 2. sleep 100 ms: a cycle of 100 + {turn0:.2f} = "
              f"{cyc:.2f} ms; a line waits about {cyc / 2:.1f} ms; busy "
              f"{turn0:.2f} / {cyc:.2f} = {100 * turn0 / cyc:.2f}% of a core;"
              f" Chetan's 1,000 phones about 1,000 × {cyc:.2f} ms = "
              f"{cyc:.0f} s")
        print(f"§2.8 3. 100,000 phones × {call_us:.3f} µs = "
              f"{g(100000 * call_us)} µs = {100000 * call_us / 1000:.1f} ms "
              f"a turn; "
              f"1,000 / {100000 * call_us / 1000:.1f} = "
              f"{1000 / (100000 * call_us / 1000):.0f} turns a second")


if __name__ == "__main__":
    main()
