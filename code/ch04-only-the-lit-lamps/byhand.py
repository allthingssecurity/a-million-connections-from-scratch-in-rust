#!/usr/bin/env python3
"""Chapter 4, "Only the lamps that are lit": every number the chapter works
out by hand, worked out again. Python's standard library only (3.9 or
newer), so that a bug in mela's Rust cannot both make a number and confirm
it.

    python3 ch04-only-the-lit-lamps/byhand.py             (from the code folder)
    python3 ch04-only-the-lit-lamps/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import statistics
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
MAC = (100, 1000, 10000)
VM = (100, 1000, 10000, 100000)
PHOTO = 30720  # Gudiya's photo, bytes (chapter 1)
READ = 4096    # the most one of mela's reads takes


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


RATE = re.compile(
    r"(\d+) phones: (\d+) up in ([\d.]+) s; threads (\d+); resident (\d+) "
    r"KiB; idle: CPU ([\d.]+)%; talking: ([\d.]+) wake-ups a second, "
    r"(?:([\d.e+]+) lines looked at, )?CPU ([\d.]+)% \(kernel ([\d.]+)%, "
    r"mela ([\d.]+)%\), ([\d.]+) µs a wake-up \((\d+) seconds\); the desk: "
    r"median ([\d.]+) ms, lowest ([\d.]+) ms, highest ([\d.]+) ms; top: "
    r"(?:SYSBSD (\d+)\+?, TIME ([\d:.]+), then SYSBSD (\d+)\+?, TIME "
    r"([\d:.]+)|-)")
LOOK = re.compile(
    r"(\d+) phones: ([\d.]+) (?:poll|wait) calls a second, CPU ([\d.]+)% "
    r"\(kernel ([\d.]+)%\), ([\d.]+) µs a call")


def rate_runs(name):
    out = []
    for line in raw(name).splitlines():
        if not line.startswith("run "):
            continue
        v = RATE.search(line).groups()
        out.append({"up": float(v[2]), "threads": int(v[3]),
                    "rss": int(v[4]), "idle": float(v[5]),
                    "wake": float(v[6]),
                    "looked": float(v[7]) if v[7] else None,
                    "cpu": float(v[8]), "kernel": float(v[9]),
                    "mela": float(v[10]), "us": float(v[11]),
                    "desk": float(v[13]), "desk_high": float(v[15]),
                    "calls": int(v[18]) - int(v[16]) if v[16] else None})
    return out


def look_runs(name):
    out = []
    for line in raw(name).splitlines():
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


def table(label, pre, kernel, sizes, poll_pre):
    """The medians of a rate and a look series, and poll's beside them."""
    med = {}
    for n in sizes:
        f = f"{pre}-{kernel}-rate-{n}.txt"
        rs = rate_runs(f)
        m = {"rss": statistics.median(r["rss"] for r in rs),
             "idle": max(r["idle"] for r in rs),
             "threads": statistics.median(r["threads"] for r in rs)}
        m["up"] = spread(f"{label} {kernel}, {n:,} phones: Chetan's {n - 1:,} up in", rs, "up", "s", 3, f)
        m["us"] = spread(f"{label} {kernel}, {n:,} phones: CPU a wake-up", rs, "us", "µs", 1, f)
        m["cpu"] = spread(f"{label} {kernel}, {n:,} phones: CPU", rs, "cpu", "%", 3, f)
        m["kernel"] = spread(f"{label} {kernel}, {n:,} phones: kernel", rs, "kernel", "%", 3, f)
        m["desk"] = spread(f"{label} {kernel}, {n:,} phones: the desk's line, median", rs, "desk", "ms", 3, f)
        m["looked"] = statistics.median(r["looked"] for r in rs)
        m["wake"] = statistics.median(r["wake"] for r in rs)
        if rs[0]["calls"] is not None:
            m["calls"] = spread(f"{label} {kernel}, {n:,} phones: top, system calls in 2 s", rs, "calls", "", 0, f)
        print(f"{label} {kernel}, {n:,} phones: resident {g(m['rss'])} KiB, threads {m['threads']:.0f}, "
              f"idle CPU at most {m['idle']:.2f}%, lines handed back a second {g(m['looked'], 1)} "
              f"for {g(m['wake'], 1)} wake-ups ({f})")
        f = f"{pre}-{kernel}-look-{n}.txt"
        m["look"] = spread(f"{label} {kernel}, {n:,} phones: one wait with nothing lit", look_runs(f), "us",
                           "µs", 3, f)
        med[n] = m
    poll = {}
    for n in sizes:
        f = f"{poll_pre}-rate-{n}.txt"
        try:
            rs = rate_runs(f)
        except FileNotFoundError:
            continue
        p = {"us": statistics.median(r["us"] for r in rs),
             "desk": statistics.median(r["desk"] for r in rs),
             "up": statistics.median(r["up"] for r in rs),
             "look": statistics.median(r["us"] for r in look_runs(f"{poll_pre}-look-{n}.txt"))}
        poll[n] = p
        print(f"{label} poll, {n:,} phones: CPU a wake-up {g(p['us'], 1)} µs, one poll call "
              f"{g(p['look'], 1)} µs, the desk {p['desk']:.3f} ms, phones up in {p['up']:.3f} s "
              f"({f}, medians)")
    return med, poll


def main():
    answers = "--answers" in sys.argv[1:]

    # The opening: chapter 3's poll server, 10,000 phones.
    t = raw("ch04-wall.txt")
    line = [l for l in t.splitlines() if "phones on the line: 10000" in l and "35.130 s" in l][0]
    looked = int(re.search(r"(\d+) lines looked at", line).group(1))
    wk = int(re.search(r"a second: (\d+) wake-ups", line).group(1))
    print(f"§4 opening: {g(looked)} lines looked at / {wk} wake-ups = {g(looked / wk)} a wake-up "
          f"(ch04-wall.txt)")

    # 4.1: the tiny example
    print(f"§4.1 five watched (5 to 9), two lit (6 and 8): the wait hands back 2; poll looked at 5, "
          f"and mela at 5 again: 5 + 5 = {5 + 5}")

    # 4.2: kevent
    print(f"§4.2 room for 1,024 lit lines of 32 bytes: 1,024 × 32 = {g(1024 * 32)} bytes; "
          f"{g(1024 * 32)} / 1,024 = {1024 * 32 // 1024} KiB")

    # 4.3: phones by file descriptor
    print(f"§4.3 a phone slot of 16 bytes, 10,000 phones: 10,000 × 16 = {g(10000 * 16)} bytes")

    # 4.4: one phone in slow motion
    t = raw("ch04-slow.txt")
    waits = [float(x) for x in re.findall(r"kqueue waited ([\d.]+) ms", t)]
    lit = re.findall(r"wake-up \d+: kqueue waited [\d.]+ ms, (\d+) lit", t)
    span = float(re.findall(r"mela echo: ([\d.]+) s:", t)[-1])
    print(f"§4.4 wake-ups: {len(waits)}, lit lines in each: {', '.join(lit)} (ch04-slow.txt)")
    print(f"§4.4 the waits: {' + '.join(g(w, 3) for w in waits)} = {sum(waits):,.2f} ms; the run's "
          f"last line at {span:.3f} s = {g(span * 1000)} ms; awake {g(span * 1000)} − {sum(waits):,.2f} = "
          f"{span * 1000 - round(sum(waits), 2):.2f} ms")
    desk = t.split("## terminal 3: the desk")[1]
    sent = float(re.search(r"sent 88 bytes at ([\d.]+) ms", desk).group(1))
    back = float(re.search(r"came back at ([\d.]+) ms", desk).group(1))
    print(f"§4.4 the desk: sent at {sent} ms, back at {back} ms: {back:.1f} − {sent:.1f} = "
          f"{back - sent:.1f} ms")

    # 4.5: the Mac, kqueue against chapter 3's poll
    print(f"§4.5 a core's second: 1,000,000 µs; 1% of it: 1,000,000 / 100 = {g(1000000 / 100)} µs")
    first = look_runs("ch04-kqueue-look-100.txt")[0]
    cpu_us = first["cpu"] * 10000
    print(f"§4.5 one wait, the first run at 100 phones: {first['cpu']}% = {first['cpu']} × 10,000 = {g(cpu_us)} µs; "
          f"{g(cpu_us)} / {g(first['calls'])} calls = {cpu_us / first['calls']:.3f} µs a call "
          f"(ch04-kqueue-look-100.txt)")
    print(f"§4.5 tiny: 1,000 µs of CPU in a second, 10 wake-ups: 1,000 / 10 = {1000 // 10} µs a wake-up")
    t = raw("ch04-kqueue-rate-10000.txt")
    line = [l for l in t.splitlines() if l.startswith("mela echo: 6.029 s:")][0]
    shown = float(re.search(r"CPU ([\d.]+)% of one core", line).group(1))
    each = float(re.search(r"([\d.]+) µs a wake-up", line).group(1))
    wk = int(re.search(r"a second: (\d+) wake-ups", line).group(1))
    exact = each * wk / 10000
    print(f"§4.5 the report line at 6.029 s: {shown}% × 10,000 = {g(shown * 10000)} µs, / {wk} = "
          f"{shown * 10000 / wk:.0f} µs; before rounding {exact:.3f}%: {exact:.3f} × 10,000 = {g(exact * 10000)} µs, "
          f"/ {wk} = {exact * 10000 / wk:.1f} µs (ch04-kqueue-rate-10000.txt)")
    print(f"§4.5 tiny: 10 µs against 2 µs: 10 / 2 = {10 // 2} times")
    mac, poll = table("§4.5", "ch04", "kqueue", MAC, "ch03")
    a, b = poll[100]["look"], poll[10000]["look"]
    print(f"§4.5 poll's empty wait, 100 to 10,000 phones: {g(b, 1)} / {g(a, 1)} = {round(b, 1) / round(a, 1):.0f} times")
    lo = min(r["us"] for r in rate_runs("ch04-kqueue-rate-100.txt"))
    hi = max(r["us"] for r in rate_runs("ch04-kqueue-rate-100.txt"))
    print(f"§4.5 kqueue at 100 phones, slowest run / fastest: {g(hi, 1)} / {g(lo, 1)} = {hi / lo:.1f} times")
    k = mac[10000]["kernel"]
    print(f"§4.5 the kernel's share at 10,000: {k:.3f}% × 10,000 = {g(k * 10000)} µs, / 100 = {k * 100:.0f} µs a wake-up")
    print(f"§4.5 two seconds at 100 wake-ups a second: 100 × 2 = {100 * 2} wake-ups")
    for n in MAC:
        print(f"§4.5 {n:,} phones: a wake-up, poll {g(poll[n]['us'], 1)} µs / kqueue {g(mac[n]['us'], 1)} µs = "
              f"{round(poll[n]['us'], 1) / round(mac[n]['us'], 1):.1f} times")
    a, b = mac[100]["us"], mac[10000]["us"]
    print(f"§4.5 kqueue from 100 to 10,000 phones: {g(b, 1)} / {g(a, 1)} = {b / a:.2f} times the CPU a wake-up "
          f"for 100 times the phones")
    print(f"§4.5 one core at {g(b, 1)} µs a wake-up: 1,000,000 / {g(b, 1)} = {g(1000000 / b)} lines a second "
          f"(poll: 1,000,000 / {g(poll[10000]['us'], 1)} = {g(1000000 / poll[10000]['us'])})")
    if "calls" in mac[10000]:
        c = mac[10000]["calls"]
        print(f"§4.5 top at 10,000: {g(c)} system calls in 2 s, 200 wake-ups: {g(c)} / 200 = {c / 200:.1f} a "
              f"wake-up")

    # 4.6: the lab VM
    t = raw("ch04-vm-setup.txt")
    secs = float(re.search(r"real \(seconds[^)]*\) ([\d.]+)", t).group(1))
    print(f"§4.6 setup.sh vm: {secs} s = {int(secs // 60)} min {secs - 60 * (secs // 60):.0f} s "
          f"(ch04-vm-setup.txt)")
    print(f"§4.6 a GiB: 1,024 × 1,024 KiB = 1,024 × 1,024 × 1,024 = {g(1024 ** 3)} bytes")
    print(f"§4.6 data=0x5 and 0x6: hexadecimal 5 and 6 are {0x5} and {0x6}; 0x2714 = {0x2714}")

    # 4.7: 100,000 phones in the VM (run.sh runs this file on the Mac
    # before the VM's part; the VM's lines come with its results)
    if not os.path.exists(os.path.join(RAW, "ch04-vm-epoll-rate-100000.txt")):
        print("§4.7 (the lab VM's results are not here yet)")
        return
    ports = 65535 - 1024 + 1
    print(f"§4.7 tiny: 3 to 5 is 3, 4 and 5: 5 − 3 + 1 = {5 - 3 + 1} numbers")
    print(f"§4.7 a phone's end numbered 1,024 to 65,535: 65,535 − 1,024 + 1 = {g(ports)} for one server port; "
          f"100,000 phones need {-(-100000 // ports)} ports: 2 × {g(ports)} = {g(2 * ports)}")
    t = raw("ch04-vm-epoll-rate-100000.txt")
    line = [l for l in t.splitlines() if l.startswith("mela echo: 70.081 s:")][0]
    shown = float(re.search(r"CPU ([\d.]+)% of one core", line).group(1))
    print(f"§4.7 the report line at 70.081 s: {shown:.2f}% × 10,000 = {g(shown * 10000)} µs, / 100 = "
          f"{shown * 10000 / 100:.0f} µs a wake-up (ch04-vm-epoll-rate-100000.txt)")
    vm, vpoll = table("§4.7", "ch04-vm", "epoll", VM, "ch04-vm-poll")
    for n in (100, 1000, 10000):
        if n in vpoll:
            print(f"§4.7 {n:,} phones in the VM: a wake-up, poll {g(vpoll[n]['us'], 1)} µs / epoll "
                  f"{g(vm[n]['us'], 1)} µs = {round(vpoll[n]['us'], 1) / round(vm[n]['us'], 1):.1f} times")
    print(f"§4.7 resident at 100,000: {g(vm[100000]['rss'])} KiB / 1,024 = {vm[100000]['rss'] / 1024:.1f} MiB")
    print(f"§4.7 an empty wait of 0.2 µs: 1,000,000 / 0.2 = {g(1000000 / 0.2)} a second; the medians from "
          f"{min(vm[n]['look'] for n in VM):.3f} to {max(vm[n]['look'] for n in VM):.3f} µs: "
          f"{max(vm[n]['look'] for n in VM):.3f} − {min(vm[n]['look'] for n in VM):.3f} = "
          f"{max(vm[n]['look'] for n in VM) - min(vm[n]['look'] for n in VM):.3f} µs")
    a, b = vm[100]["us"], vm[100000]["us"]
    print(f"§4.7 epoll from 100 to 100,000 phones: {g(b, 1)} / {g(a, 1)} = {b / a:.2f} times the CPU a wake-up "
          f"for 1,000 times the phones")
    t = raw("ch04-vm-trace-10000.txt")
    pw = int(re.search(r"epoll_pwait: (\d+) calls", t).group(1))
    one = int(re.search(r"epoll_pwait returned 1: (\d+) times", t).group(1))
    print(f"§4.7 a poll call at 100,000 if each line cost what it did at 10,000: 10 × "
          f"{g(vpoll[10000]['look'], 1)} = {g(10 * round(vpoll[10000]['look'], 1))} µs")
    a, b = vm[10000]["up"], vm[100000]["up"]
    print(f"§4.7 phones all connected: ten times 9,999's {a:.3f} s is 10 × {a:.3f} = {10 * a:.2f} s; "
          f"99,999 took {b:.3f} s: {b:.3f} / {a:.3f} = {b / a:.0f} times")
    print(f"§4.7 strace at 10,000 phones: {pw} epoll_pwait calls, {one} of them returned 1 "
          f"(ch04-vm-trace-10000.txt); the desk's call, first line, 500 lines, hang-up: 1 + 1 + 500 + 1 = "
          f"{1 + 1 + 500 + 1}")

    lamp_and_drop()
    if answers:
        your_turn(mac, poll)


def lamp_and_drop():
    # 4.8: the lamp
    print(f"§4.8 tiny: 10 bytes read at most 4 at a time: 4, 4 and 10 − 8 = {10 - 8}; 10 / 4 = {10 / 4}: "
          f"{-(-10 // 4)} reads")
    full, rest = divmod(PHOTO, READ)
    print(f"§4.8 {g(PHOTO)} / {g(READ)} = {PHOTO / READ}; {full} × {g(READ)} = {g(full * READ)}; "
          f"{g(PHOTO)} − {g(full * READ)} = {g(rest)}: {full + 1} reads")
    t = raw("ch04-photo-lamp.txt")
    left = [int(x) for x in re.findall(r"(\d+) bytes waiting", t) if int(x) > 0]
    print(f"§4.8 bytes waiting before each read: {', '.join(g(x) for x in left)} (ch04-photo-lamp.txt)")
    print(f"§4.8 30,720 − 4,096 = {g(PHOTO - READ)}; 26,624 − 4,096 = {g(PHOTO - 2 * READ)}")

    # 4.9: Karan's drop and Aditi's
    for name in ("ch04-photo-karan.txt", "ch04-vm-photo-karan.txt"):
        t = raw(name)
        back = int(re.search(r"waited 10 s: (\d+) of 30720", t).group(1))
        q = re.search(r"^(?:tcp4\s+)?(\d+)\s+0\s+127\.0\.0\.1[.:](?:2300|10000)\s", t, re.M)
        print(f"§4.9 Karan's drop: {g(back)} of {g(PHOTO)} came back; waiting in the kernel "
              f"{g(int(q.group(1)))} = {g(PHOTO)} − {g(back)} = {g(PHOTO - back)} ({name})")
    print(f"§4.9 the bytes left in pieces of 4,096: {g(PHOTO - READ)} / {g(READ)} = {(PHOTO - READ) / READ}")
    t = raw("ch04-vm-photo-karan.txt")
    ts = re.findall(r"^<pid>\s+(\d+):(\d+):([\d.]+) (\w+)\(", t, re.M)
    secs = [(int(h) * 3600 + int(m) * 60 + float(s), call) for h, m, s, call in ts]
    # The longest sleep: an epoll_pwait to the call after it (strace stamps a
    # call when it starts), from the photo's first piece to the hang-up.
    gaps = [secs[k + 1][0] - secs[k][0] for k in range(len(secs) - 1) if secs[k][1] == "epoll_pwait"]
    print(f"§4.9 the VM: the longest epoll_pwait slept {max(gaps):.1f} s, until the desk hung up "
          f"(ch04-vm-photo-karan.txt)")
    t = raw("ch04-photo-karan.txt")
    w = re.findall(r"wake-up (\d+): kqueue waited ([\d.]+) ms", t)
    print(f"§4.9 the Mac: wake-up {w[2][0]} came {float(w[2][1]) / 1000:.1f} s after the first piece, when the desk "
          f"hung up; {len(w)} wake-ups in the run (ch04-photo-karan.txt)")
    for name in ("ch04-photo-karan-ten.txt", "ch04-vm-photo-karan-ten.txt"):
        got = re.findall(r"^run \d+: (\d+) of 30720", raw(name), re.M)
        tally = {b: got.count(b) for b in sorted(set(got), key=int)}
        print(f"§4.9 {len(got)} runs of Karan's drop: " + ", ".join(f"{g(int(b))} bytes back in {c}" for b, c in tally.items())
              + f"; 8,192 is 2 × 4,096 ({name})")
    t = raw("ch04-photo-drain.txt")
    reads = [int(x) for x in re.findall(r"read and write phone 1 -> (\d+) bytes", t)]
    wakes = len(re.findall(r"wake-up \d+:", t))
    print(f"§4.9 Aditi's drop: reads {' + '.join(g(r) for r in reads)} = {g(sum(reads))}, then \"not now\"; "
          f"7 × 4,096 + 2,048 = {g(7 * 4096 + 2048)}; {wakes} wake-ups in the run (ch04-photo-drain.txt)")
    print(f"§4.9 the lamp needed 8 wake-ups for the photo, the drained drop 1: 8 − 1 = {8 - 1} fewer")

    # 4.10: dates
    print(f"§4.10 FreeBSD 4.1, July 2000; Linux 2.5.45, October 2002: about {2002 - 2000} and a half years "
          f"apart; 2026 − 2003 = {2026 - 2003} years of stable Linux with epoll")



def your_turn(mac, poll):
    if True:
        print("-- answers --")
        n, lines = 20000, 300
        print(f"1. {lines} lines from {lines} phones: epoll hands back {lines} entries in the second, one a "
              f"wake-up; poll would look at {g(n + 1)} entries a wake-up: {lines} × {g(n + 1)} = "
              f"{g(lines * (n + 1))}")
        sent = 10000
        print(f"2. Karan's drop: one read of {g(READ)} comes back, {g(sent)} − {g(READ)} = {g(sent - READ)} wait "
              f"in the kernel; the drained drop: {g(READ)} + {g(READ)} + {g(sent - 2 * READ)} = {g(sent)}, "
              f"3 reads and a fourth that says \"not now\": 4 reads")
        b = mac[10000]["us"]
        print(f"3. at {g(b, 1)} µs a wake-up, one core: 1,000,000 / {g(b, 1)} = {g(1000000 / b)} lines a "
              f"second; with poll at {g(poll[10000]['us'], 1)} µs: {g(1000000 / poll[10000]['us'])}")


if __name__ == "__main__":
    main()
