#!/usr/bin/env python3
"""Chapter 3, "A lamp per line": every number the chapter works out by
hand, worked out again. Python's standard library only (3.9 or newer), so
that a bug in mela's Rust cannot both make a number and confirm it.

    python3 ch03-a-lamp-per-line/byhand.py             (from the code folder)
    python3 ch03-a-lamp-per-line/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import statistics
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
NS = (100, 1000, 10000)


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


RATE = re.compile(
    r"(\d+) phones: (\d+) up in ([\d.]+) s; threads (\d+); resident (\d+) "
    r"KiB; idle: CPU ([\d.]+)%; talking: ([\d.]+) wake-ups a second, CPU "
    r"([\d.]+)% \(kernel ([\d.]+)%, mela ([\d.]+)%\), ([\d.]+) µs a wake-up "
    r"\((\d+) seconds\); the desk: median ([\d.]+) ms, lowest ([\d.]+) ms, "
    r"highest ([\d.]+) ms; top: SYSBSD (\d+)\+?, TIME ([\d:.]+), then "
    r"SYSBSD (\d+)\+?, TIME ([\d:.]+)")
LOOK = re.compile(
    r"(\d+) phones: ([\d.]+) poll calls a second, CPU ([\d.]+)% \(kernel "
    r"([\d.]+)%\), ([\d.]+) µs a call")


def rate_runs(n):
    out = []
    for line in raw(f"ch03-rate-{n}.txt").splitlines():
        if not line.startswith("run "):
            continue
        v = RATE.search(line).groups()
        out.append({"up": float(v[2]), "threads": int(v[3]),
                    "rss": int(v[4]), "idle": float(v[5]),
                    "wake": float(v[6]), "cpu": float(v[7]),
                    "kernel": float(v[8]), "mela": float(v[9]),
                    "us": float(v[10]), "desk": float(v[12]),
                    "desk_high": float(v[14]),
                    "calls": int(v[17]) - int(v[15])})
    return out


def look_runs(n):
    out = []
    for line in raw(f"ch03-look-{n}.txt").splitlines():
        if line.startswith("run "):
            v = LOOK.search(line).groups()
            out.append({"calls": float(v[1]), "cpu": float(v[2]),
                        "kernel": float(v[3]), "us": float(v[4])})
    return out


def spread(what, rs, key, unit, d=1, name=""):
    vs = sorted(r[key] for r in rs)
    m = statistics.median(vs)
    print(f"{what}: runs {', '.join(g(v, d) for v in vs)} {unit}; median "
          f"{g(m, d)}, lowest {g(vs[0], d)}, highest {g(vs[-1], d)}"
          + (f" ({name})" if name else ""))
    return m


def report_lines(text, mark):
    return [l for l in text.splitlines() if mark in l]


def main():
    answers = "--answers" in sys.argv[1:]

    # 3.1: chapter 2's loop and the poll loop, nobody calling
    t = raw("ch03-idle.txt")
    ask, pol = t.split("## mela echo --poll")
    turns = [int(x) for x in re.findall(r"a second: (\d+) turns", ask)]
    cpu = [float(x) for x in re.findall(r"CPU ([\d.]+)% of one core", ask)]
    print(f"§3.1 chapter 2's loop, nobody calling: median {g(statistics.median(turns))} "
          f"\"not now\"s a second, CPU {statistics.median(cpu):.1f}% (ch03-idle.txt)")
    wk = [int(x) for x in re.findall(r"a second: (\d+) wake-ups", pol)]
    cpu = [float(x) for x in re.findall(r"CPU ([\d.]+)% of one core", pol)]
    print(f"§3.1 the poll loop, nobody calling: {sum(wk)} wake-ups in "
          f"{len(wk)} seconds, CPU at most {max(cpu):.2f}% (ch03-idle.txt)")
    calls = [int(x.rstrip("+")) for x in re.findall(r"^\s*\d+\s+[\d.]+\s+(\d+\+?)", pol, re.M)]
    print(f"§3.1 top: {calls[1]:,} system calls so far, then {calls[2]:,}: "
          f"{calls[2]:,} − {calls[1]:,} = {calls[2] - calls[1]} in 2 s, "
          f"{calls[2] - calls[1]} / 2 = {(calls[2] - calls[1]) // 2} a second")

    # 3.2: one bit a line
    worth = [2 ** b for b in range(6)]
    print(f"§3.2 each bit worth twice the one to its right, bits 0 to 5: "
          f"{', '.join(str(w) for w in worth)}; bit 3: 2 × 2 × 2 = {2 * 2 * 2}")
    print(f"§3.2 bits 3, 4 and 5 of the first byte: 8 + 16 + 32 = {8 + 16 + 32}")
    print(f"§3.2 bits 0 to 5 are {len(range(0, 6))} bits: the highest file "
          f"descriptor 5, plus 1: nfds = {5 + 1}")
    print(f"§3.2 2^10 = {g(2 ** 10)}; 16 bits / 8 = {16 // 8} bytes; FD_SETSIZE "
          f"1,024 bits / 8 = {1024 // 8} bytes")

    # 3.3: the picture of memory
    print(f"§3.3 the set in boxes 1,000 on: 1,000 + 128 = {g(1000 + 128)}, so "
          f"boxes 1,000 to {1000 + 128 - 1:,}")
    print(f"§3.3 told 2,048 bits: 2,048 / 8 = {2048 // 8} bytes, boxes 1,000 "
          f"to {1000 + 256 - 1:,}; {1000 + 256 - 1:,} − 1,128 + 1 = "
          f"{1000 + 256 - 1 - 1128 + 1} of them not the set's")

    # 3.4: Karan's select
    t = raw("ch03-select.txt")
    fd = int(re.search(r"listening on .*, file descriptor (\d+), select", t).group(1))
    first = int(re.search(r"phone (\d+) from .* is file descriptor 1024", t).group(1))
    replied = int(re.search(r"(\d+) replied", t).group(1))
    print(f"§3.4 a strip of 8 bits with 0 to 3 taken: 8 − 4 = {8 - 4} phones")
    print(f"§3.4 file descriptors 0, 1, 2 and the listening socket {fd}: "
          f"1,024 − 4 = {1024 - 4} phones fit (ch03-select.txt: {replied} replied, "
          f"phone {first} did not fit)")
    print(f"§3.4 2,000 − {replied:,} = {2000 - replied} phones hung up on")
    print(f"§3.4 Karan's set: 2,048 bits / 8 = {2048 // 8} bytes; file descriptor "
          f"1,024 + 1: nfds = {1024 + 1} (ch03-select-bigger.txt)")
    print(f"§3.4 the bigger set: 2,000 − 1,021 = {2000 - 1021} refused")
    print(f"§3.4 (box) 4.2BSD, 1983: 2026 − 1983 = {2026 - 1983} years")

    # 3.5: a list instead of bits
    print(f"§3.5 one pollfd: 4 + 2 + 2 = {4 + 2 + 2} bytes")
    print(f"§3.5 three phones and the listening socket: 4 × 8 = {4 * 8} bytes")
    print(f"§3.5 10,000 phones and the listening socket: 10,001 × 8 = "
          f"{g(10001 * 8)} bytes")
    print(f"§3.5 the Mac's poll: at most 10,240 lines, 10,240 − 1 = "
          f"{g(10240 - 1)} phones and the listening socket")

    # 3.6: one phone in slow motion
    t = raw("ch03-slow.txt")
    wakes = re.findall(r"wake-up (\d+): poll over (\d+) lines? waited ([\d.]+) ms", t)
    print(f"§3.6 wake-ups in the whole run: {len(wakes)} (ch03-slow.txt)")
    waited = sum(float(w[2]) for w in wakes)
    span = float(re.findall(r"mela echo: ([\d.]+) s:", t)[-1])
    print(f"§3.6 the six waits: {' + '.join(g(float(w[2]), 3) for w in wakes)} "
          f"= {waited:,.3f} ms")
    print(f"§3.6 time inside poll, waiting: {waited:,.3f} ms of the server's "
          f"{span:.3f} s = {span * 1000:,.0f} ms")
    desk = t.split("## terminal 3: the desk")[1]
    sent = float(re.search(r"sent 88 bytes at ([\d.]+) ms", desk).group(1))
    back = float(re.search(r"came back at ([\d.]+) ms", desk).group(1))
    print(f"§3.6 the desk: sent at {sent} ms, back at {back} ms: "
          f"{back:.1f} − {sent:.1f} = {back - sent:.1f} ms")
    c2 = raw("ch02-slow.txt")
    last = max(int(x) for x in re.findall(r"turn (\d+):", c2))
    print(f"§3.6 chapter 2's loop, the same run: {g(last)} turns "
          f"(ch02-slow.txt); this one: {len(wakes)} wake-ups")

    # 3.7: nobody calling, as the chapter reads it
    print(f"§3.7 1% of a second: 1,000 ms / 100 = {1000 / 100:.0f} ms; 0.01% is "
          f"a hundred times less: 10 / 100 = {10 / 100:.1f} ms = "
          f"{0.1 * 1000:.0f} µs")
    st = sorted(turns)
    assert len(st) == 6
    print(f"§3.7 chapter 2's loop, median of six report lines: "
          f"({g(st[2])} + {g(st[3])}) / 2 = {g((st[2] + st[3]) / 2)} calls a second")

    # 3.7 and 3.8: the runs at 100, 1,000 and 10,000
    rate = {n: rate_runs(n) for n in NS}
    look = {n: look_runs(n) for n in NS}
    med = {}
    for n in NS:
        f = f"ch03-rate-{n}.txt"
        rs = rate[n]
        m = {}
        m["up"] = spread(f"§3.7 {n} phones: Chetan's {n - 1} up in", rs, "up", "s", 3, f)
        m["idle"] = max(r["idle"] for r in rs)
        print(f"§3.7 {n} phones, all silent: CPU at most {m['idle']:.2f}% in "
              f"{len(rs)} runs ({f})")
        m["rss"] = spread(f"§3.7 {n} phones: resident", rs, "rss", "KiB", 0, f)
        m["threads"] = statistics.median(r["threads"] for r in rs)
        m["wake"] = spread(f"§3.8 {n} phones, the desk at 100 lines a second: "
                           f"wake-ups a second", rs, "wake", "", 1, f)
        m["cpu"] = spread(f"§3.8 {n} phones: CPU", rs, "cpu", "%", 3, f)
        m["kernel"] = spread(f"§3.8 {n} phones: kernel", rs, "kernel", "%", 3, f)
        m["mela"] = spread(f"§3.8 {n} phones: mela", rs, "mela", "%", 3, f)
        m["us"] = spread(f"§3.8 {n} phones: CPU a wake-up", rs, "us", "µs", 1, f)
        m["desk"] = spread(f"§3.8 {n} phones: the desk's line, median", rs, "desk", "ms", 3, f)
        m["desk_high"] = spread(f"§3.8 {n} phones: the desk's line, highest", rs,
                                "desk_high", "ms", 3, f)
        m["calls"] = spread(f"§3.8 {n} phones: top, system calls in 2 s", rs,
                            "calls", "", 0, f)
        f = f"ch03-look-{n}.txt"
        m["look"] = spread(f"§3.8 {n} phones: one poll call, CPU", look[n], "us",
                           "µs", 1, f)
        m["look_calls"] = spread(f"§3.8 {n} phones: poll calls a second", look[n],
                                 "calls", "", 0, f)
        m["look_cpu"] = spread(f"§3.8 {n} phones: CPU, poll never waiting",
                               look[n], "cpu", "%", 1, f)
        med[n] = m

    # 3.7: memory per phone
    d = med[10000]["rss"] - med[100]["rss"]
    print(f"§3.7 more phones: 10,000 − 100 = {g(10000 - 100)}; resident: "
          f"{g(med[10000]['rss'])} − {g(med[100]['rss'])} = {g(d)} KiB")
    print(f"§3.7 {g(d)} × 1,024 = {g(d * 1024)} bytes; {g(d * 1024)} / 9,900 = "
          f"{d * 1024 / 9900:.1f}, {d * 1024 / 9900:.0f} bytes a phone")
    print(f"§3.7 a phone on the lists: 16 + 8 = {16 + 8} bytes")

    # 3.8: one poll call, worked from the first run at 100 lines
    print(f"§3.8 tiny numbers: 0.5 s of CPU over 10 calls: 0.5 / 10 = "
          f"{0.5 / 10:.2f} s a call")
    v = LOOK.search([l for l in raw("ch03-look-100.txt").splitlines()
                     if l.startswith("run 1:")][0]).groups()
    c1, p1 = float(v[1]), float(v[2])
    print(f"§3.8 ch03-look-100.txt, run 1: {p1}% of a second = {p1} × 10,000 = "
          f"{g(p1 * 10000)} µs; {g(p1 * 10000)} / {g(c1, 1)} calls = "
          f"{p1 * 10000 / c1:.1f} µs a call (the line says {v[4]})")
    print(f"§3.8 the desk: every 10 ms is 1,000 / 10 = {1000 // 10} lines a "
          f"second; 500 lines in 500 / 100 = {500 // 100} s")
    t = raw("ch03-rate-10000.txt")
    m28 = re.search(r"28\.122 s: .*?(\d+) wake-ups, (\d+) lines looked at; CPU "
                    r"([\d.]+)% .*?([\d.]+) µs a wake-up", t)
    wk, lk, pc, us = int(m28[1]), int(m28[2]), float(m28[3]), m28[4]
    print(f"§3.8 the report line at 28.122 s: {g(lk)} / {wk} = {g(lk / wk)} "
          f"lines a wake-up")
    print(f"§3.8 1% of a second: 1,000,000 / 100 = {g(1e6 / 100)} µs; {pc}% is "
          f"{pc} × 10,000 = {g(pc * 10000)} µs; / {wk} = {g(pc * 10000 / wk, 1)}"
          f" µs a wake-up (the line says {us})")
    print(f"§3.8 a straight line: 2 µs a line: 10 × 2 = {10 * 2} µs, "
          f"100 × 2 = {100 * 2} µs")

    # 3.8: by hand from the medians
    for n in NS:
        m = med[n]
        print(f"§3.8 {n} phones: one poll call {g(m['look'], 1)} µs / {g(n)} lines = "
              f"{m['look'] / n:.3f} µs a line")
    for n in NS:
        m = med[n]
        print(f"§3.8 {n} phones: {m['cpu']:g}% of one second is "
              f"{m['cpu'] * 10000:,.0f} µs of CPU; / {m['wake']:g} wake-ups = "
              f"{m['cpu'] * 10000 / m['wake']:,.0f} µs a wake-up (the report "
              f"lines' own median: {g(m['us'], 1)} µs)")
    m = med[10000]
    print(f"§3.8 10000 phones: the CPU row / 100 instead of the wake-ups: "
          f"{m['cpu']:.3f} × 10,000 / 100 = {m['cpu'] * 100:,.1f} µs")
    for n in NS:
        m = med[n]
        print(f"§3.8 {n} phones: kernel {m['kernel']:g}% of {m['cpu']:g}% = "
              f"{m['kernel'] / m['cpu'] * 100:.0f} in 100")
    for n in NS:
        m = med[n]
        print(f"§3.8 {n} phones: {g(m['calls'])} system calls in 2 s, about "
              f"{g(m['wake'] * 2)} wake-ups: {m['calls'] / (m['wake'] * 2):.1f} a wake-up")
    print(f"§3.8 100 wake-ups a second × 2 s = {100 * 2}; 642 / 200 = "
          f"{642 / 200:.1f} system calls a wake-up")
    m = med[10000]
    print(f"§3.8 10000 phones: mela's walk: {m['cpu']:.3f} − {m['kernel']:.3f} = "
          f"{m['cpu'] - m['kernel']:.3f}%")
    a, b, c = (med[n]["look"] for n in NS)
    print(f"§3.8 one poll call: 1,000 against 100 lines: {b:,.1f} / {a:,.1f} = "
          f"{b / a:.1f} times; 10,000 against 1,000: {c:,.1f} / {b:,.1f} = {c / b:.1f} times")
    print(f"§3.8 tiny numbers: a quarter of a second each: 1 / 0.25 = "
          f"{1 / 0.25:.0f} a second")
    w = med[10000]["us"]
    print(f"§3.8 at 10,000 phones: 1,000 lines a second × {g(w, 1)} µs = "
          f"{1000 * w / 1e6:.2f} s of CPU a second")
    print(f"§3.8 one core is 1,000,000 µs a second: 1,000,000 / {g(w, 1)} = "
          f"{1e6 / w:.0f} wake-ups a second at most")

    # 3.9: Kegel's page
    print(f"§3.9 Kegel's page, 1999: 2026 − 1999 = {2026 - 1999} years")

    # 3.10: a million, on paper
    look10 = med[10000]["look"]
    times = 1000000 // 10000
    call = times * look10
    print(f"§3.10 a million lines: 1,000,000 / 10,000 = {times} times 10,000; "
          f"{times} × {g(look10, 1)} µs = {g(call)} µs")
    print(f"§3.10 {g(call)} µs / 1,000,000 = {call / 1e6:.2f} s a poll call")
    cpu_s = round(100 * round(call / 1e6, 2))
    print(f"§3.10 100 lines a second × {call / 1e6:.2f} s = {cpu_s} s of CPU "
          f"each second; {cpu_s} s / 1 s = {cpu_s} cores")
    print(f"§3.10 the Mac's poll takes 10,240 lines: 1,000,000 / 10,240 = "
          f"{1000000 / 10240:.1f}")
    full = 1000000 // 10240
    print(f"§3.10 {full} full lists hold {full} × 10,240 = {g(full * 10240)}; "
          f"the other {g(1000000 - full * 10240)} need a {-(-1000000 // 10240)}th")

    if answers:
        print("-- answers --")
        print(f"§3.11 1: bits 6 and 9: the first byte 64 (bit 6), the second "
              f"byte 2 (bit 9 is bit 1 of byte 2); nfds = 9 + 1 = {9 + 1}")
        print(f"§3.11 2: 2,000 phones and the listening socket: 2,001 × 8 = "
              f"{g(2001 * 8)} bytes")
        u = med[1000]['us']
        print(f"§3.11 3: 1,000 lines a second at 1,000 phones: 1,000 × "
              f"{g(u, 1)} µs = {g(1000 * u)} µs of CPU each second; "
              f"{g(1000 * u)} / 1,000,000 = {1000 * u / 1e6:.3f} s; "
              f"{1000 * u / 1e6:.3f} × 100 = {u / 10:.1f}% of one core")


if __name__ == "__main__":
    main()
