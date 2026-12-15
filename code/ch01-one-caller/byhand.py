#!/usr/bin/env python3
"""Chapter 1, "One caller at a time": every number the chapter works out by
hand, worked out again. Python's standard library only (3.9 or newer), so
that a bug in mela's Rust cannot both make a number and confirm it.

    python3 ch01-one-caller/byhand.py             (from the code folder)
    python3 ch01-one-caller/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import statistics
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
KIB = 1024
GIB_IN_KIB = 1024 * 1024
TIB_IN_KIB = 1024 * 1024 * 1024
MILLION = 1000000


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


def runs(n):
    """The five runs of ch01-threads-N.txt, one dict per run."""
    name = f"ch01-threads-{n}.txt"
    out = []
    for line in raw(name).splitlines():
        m = re.match(r"run (\d+): (\d+) phones in ([\d.]+) s; before: rss (\d+)"
                     r" KiB, vsz (\d+) KiB; held: rss (\d+) KiB, vsz (\d+) KiB,"
                     r" threads (\d+); starting threads took ([\d.]+) ms", line)
        if m:
            v = m.groups()
            out.append({"secs": float(v[2]), "rss0": int(v[3]),
                        "vsz0": int(v[4]), "rss": int(v[5]), "vsz": int(v[6]),
                        "threads": int(v[7]), "spawn_ms": float(v[8])})
    return name, out


def median_line(sec, what, values, unit, d=0):
    vs = sorted(values)
    m = statistics.median(vs)
    print(f"{sec} {what}: runs {', '.join(g(v, d) for v in vs)} {unit}; "
          f"median {g(m, d)}, lowest {g(vs[0], d)}, highest {g(vs[-1], d)}")
    return m


def main():
    answers = "--answers" in sys.argv[1:]

    # 1.1 Gudiya's announcement
    line = ("Gudiya, 5 years, red frock, lost near ghat 3. "
            "Her mother waits at the khoya-paaya tent.\n")
    print(f"§1.1 Gudiya's announcement: {len(line) - 1} letters and spaces "
          f"+ 1 newline = {len(line)} bytes")
    print(f"§1.1 her photo: 30 × 1,024 = {g(30 * KIB)} bytes, 30 KiB")
    print(f"§1.1 a KiB: 2^10 = {g(2 ** 10)} bytes; a KB is 1,000, "
          f"{g(2 ** 10 - 1000)} bytes fewer in every 1,000, "
          f"{g((2 ** 10 - 1000) / 10, 1)} in 100")

    # 1.2 an address and a port
    print(f"§1.2 two digits: 4 × 10 + 7 = {4 * 10 + 7}")
    hi, lo = divmod(2300, 256)
    print(f"§1.2 port 2300: {hi} × 256 = {g(hi * 256)}, and {g(hi * 256)} + "
          f"{lo} = {g(hi * 256 + lo)}: the bytes {hi} and {lo}")
    print(f"§1.2 the biggest port: 255 × 256 + 255 = {g(255 * 256 + 255)}; "
          f"256 × 256 = {g(256 * 256)} ports")
    print(f"§1.2 hexadecimal: 7 × 16 = {7 * 16}, and {7 * 16} + 15 = "
          f"{7 * 16 + 15}: 7f; 127.0.0.1 is the bytes 7f 00 00 01")
    print(f"§1.2 hexadecimal: {lo // 16} × 16 = {lo // 16 * 16}, and "
          f"{lo // 16 * 16} + {lo % 16} = {lo}: {lo:02x}; port 2300 is "
          f"{hi:02x} {lo:02x}")

    # 1.4: one phone
    t = raw("ch01-one-phone.txt")
    a = float(re.search(r"sent 88 bytes at ([\d.]+) ms", t).group(1))
    b = float(re.search(r"came back at ([\d.]+) ms", t).group(1))
    print(f"§1.4 one phone (ch01-one-phone.txt): back {g(b, 1)} − sent {g(a, 1)}"
          f" = {g(b - a, 1)} ms")
    print("§1.4 a second is 1,000 ms; 0.1 ms is a tenth of one")
    tail = raw("ch01-second-phone.txt").split("## while phone 2 waited: ps")[1]
    rss1 = re.search(r"rss (\d+) KiB", tail).group(1)
    th1 = re.search(r"threads (\d+)", tail).group(1)
    print(f"§1.4 the one-at-a-time server's memory (ch01-second-phone.txt, read "
          f"in §1.5): {g(int(rss1))} KiB, {th1} thread; {g(int(rss1))} × 1,024 "
          f"= {g(int(rss1) * KIB)} bytes, about 2 million")

    # 1.5: the bytes that came back
    desk = "the desk, testing\n"
    ghat = "ghat 3, is anyone there?\n"
    print(f"§1.5 nc's lines: '{desk[:-1]}' {len(desk) - 1} + 1 = {len(desk)}"
          f" bytes; '{ghat[:-1]}' {len(ghat) - 1} + 1 = {len(ghat)} bytes")
    t = raw("ch01-second-phone.txt").split("## terminal 3")[1]
    sent = float(re.search(r"sent 88 bytes at ([\d.]+) ms", t).group(1))
    back = float(re.search(r"came back at ([\d.]+) ms", t).group(1))
    print(f"§1.5 phone 2 waited (ch01-second-phone.txt): {g(back, 1)} − "
          f"{g(sent, 1)} = {g(back - sent, 1)} ms")


    # 1.6: Karan's server with one phone on the line
    t = raw("ch01-threads-two.txt")
    desk = t.split("## terminal 3")[1]
    a = float(re.search(r"sent 88 bytes at ([\d.]+) ms", desk).group(1))
    b = float(re.search(r"came back at ([\d.]+) ms", desk).group(1))
    print(f"§1.6 the desk, a thread per phone: back {g(b, 1)} − sent {g(a, 1)}"
          f" = {g(b - a, 1)} ms")
    print(f"§1.6 a MiB: 1,024 × 1,024 = {g(KIB * KIB)} bytes; Rust's stack: "
          f"2 MiB = 2 × 1,024 = {g(2 * KIB)} KiB")
    page = int(re.search(r"hw.pagesize: (\d+)", raw("ch01-limits.txt")).group(1))
    print(f"§1.6 a page (ch01-limits.txt): {g(page)} / 1,024 = {g(page / KIB)} "
          f"KiB")
    rv = [(int(x), int(y)) for x, y in
          re.findall(r"resident (\d+) KiB, virtual (\d+) KiB", t)][:2]
    dr = rv[1][0] - rv[0][0]
    print(f"§1.6 one more thread (ch01-threads-two.txt): resident {g(rv[1][0])}"
          f" − {g(rv[0][0])} = {g(dr)} KiB, {g(dr / (page / KIB))} pages; "
          f"virtual {g(rv[1][1])} − {g(rv[0][1])} = "
          f"{g(rv[1][1] - rv[0][1])} KiB")
    print(f"§1.6 the virtual size itself: {g(rv[0][1])} KiB, about "
          f"{g(rv[0][1] / MILLION)} million KiB")
    # 1.7: 256 open files
    print("§1.7 a new terminal's 256 open files (ch01-too-many.txt): "
          "253 phones + 3 standard files = 256")

    # 1.7 what a thread costs
    per = {}
    for n in (1000, 10000):
        name, rs = runs(n)
        sec = "§1.7"
        print(f"{sec} {g(n)} phones ({name}, {len(rs)} runs):")
        secs = median_line(sec, f"  Chetan's time, {g(n)} phones",
                           [r["secs"] for r in rs], "s", 3)
        rss = median_line(sec, "  resident while held",
                          [r["rss"] for r in rs], "KiB")
        rss0 = median_line(sec, "  resident before",
                           [r["rss0"] for r in rs], "KiB")
        dv = median_line(sec, "  virtual size grew by",
                         [r["vsz"] - r["vsz0"] for r in rs], "KiB")
        sp = median_line(sec, "  starting the threads took",
                         [r["spawn_ms"] for r in rs], "ms", 2)
        th = rs[0]["threads"]
        print(f"{sec}   threads: {g(n)} phones + main + report = {g(th)}")
        r_each = (rss - rss0) / n
        v_each = dv / n
        s_each = sp * 1000 / n
        print(f"{sec}   resident a phone: {g(rss)} − {g(rss0)} = "
              f"{g(rss - rss0)} KiB; {g(rss - rss0)} / {g(n)} = "
              f"{g(r_each, 2)} KiB")
        print(f"{sec}   virtual a phone: {g(dv)} / {g(n)} = "
              f"{g(v_each, 1)} KiB; {g(v_each, 1)} / 1,024 = "
              f"{g(v_each / KIB, 2)} MiB")
        print(f"{sec}   starting one thread: {g(sp, 2)} ms = {g(sp, 2)} × "
              f"1,000 = {g(sp * 1000)} µs; {g(sp * 1000)} / {g(n)} = "
              f"{g(s_each, 2)} µs")
        print(f"{sec}   Chetan's time a phone: {g(secs, 3)} s / {g(n)} = "
              f"{g(secs * 1000 / n, 3)} ms")
        per[n] = (r_each, v_each, s_each, rss, secs)
    print("§1.7 a shared bill: ₹300 / 3 = ₹100 each")
    a0 = per[1000][0] * 1000
    a1 = per[10000][0] * 10000
    print(f"§1.7 resident the phones added: {g(a0)} KiB at 1,000, {g(a1)} KiB "
          f"at 10,000: {g(a1)} / {g(a0)} = {g(a1 / a0, 1)} times")
    print(f"§1.7 resident, 10,000 against 1,000: {g(per[10000][3])} / "
          f"{g(per[1000][3])} = {g(per[10000][3] / per[1000][3], 1)} times")
    print(f"§1.7 Chetan's time, 10,000 against 1,000: {g(per[10000][4], 3)} / "
          f"{g(per[1000][4], 3)} = {g(per[10000][4] / per[1000][4], 1)} times")
    _, rs = runs(10000)
    mid = [r for r in rs if r["secs"] == per[10000][4]][0]
    print(f"§1.7 starting threads in the run with the median time: "
          f"{g(mid['spawn_ms'], 2)} / {g(mid['secs'] * 1000)} ms = "
          f"{g(mid['spawn_ms'] / (mid['secs'] * 1000), 3)}, about "
          f"{g(100 * mid['spawn_ms'] / (mid['secs'] * 1000))} in every 100")
    for n in (1000, 10000):
        dv = statistics.median([r["vsz"] - r["vsz0"] for r in runs(n)[1]])
        print(f"§1.7 virtual grew at {g(n)}: {g(dv)} KiB / 1,048,576 = "
              f"{g(dv / GIB_IN_KIB, 1)} GiB")
    print(f"§1.7 resident at 10,000: {g(per[10000][3])} KiB / 1,024 = "
          f"{g(per[10000][3] / KIB, 1)} MiB")
    v = raw("ch01-threads-10000.txt")
    seen = [(a, int(b)) for a, b in
            re.findall(r"([\d.]+) s: phones on the line: (\d+),", v)]
    for (t0, n0), (t1, n1) in zip(seen[1:3], seen[2:4]):
        print(f"§1.7 phones between the reports at {t0} s and {t1} s: "
              f"{g(n1)} − {g(n0)} = {g(n1 - n0)}")
    m = re.search(r"^Stack\s+([\d.]+)G\s+([\d.]+)M\s+\S+.*?(\d+)\s*$", v, re.M)
    stack_res_mib, regions = float(m.group(2)), int(m.group(3))
    print(f"§1.7 vmmap, stacks resident (ch01-threads-10000.txt): "
          f"{stack_res_mib} MiB = {stack_res_mib} × 1,024 = "
          f"{g(stack_res_mib * KIB)} KiB; {g(stack_res_mib * KIB)} / "
          f"{g(regions)} stacks = {g(stack_res_mib * KIB / regions, 1)} KiB, "
          f"one 16 KiB page each")
    g1 = float(re.search(r"^Stack Guard\s+([\d.]+)M", raw("ch01-threads-1000.txt"),
                         re.M).group(1))
    g2 = float(re.search(r"^Stack Guard\s+([\d.]+)M", v, re.M).group(1))
    print(f"§1.7 vmmap, stack guards: ({g2} − {g1}) MiB / 9,000 more threads = "
          f"{g((g2 - g1) * KIB / 9000, 1)} KiB each")

    # 1.8 a million: a hundred crowds of 10,000
    _, rs = runs(10000)
    rss, rss0 = per[10000][3], statistics.median([r["rss0"] for r in rs])
    brought = rss - rss0
    dv = statistics.median([r["vsz"] - r["vsz0"] for r in rs])
    sp = statistics.median([r["spawn_ms"] for r in rs])
    print(f"§1.8 key card: memory {g(brought)} KiB, addresses {g(dv)} KiB, "
          f"starting {g(sp, 2)} ms (the 10,000-phone medians)")
    print(f"§1.8 a million: 100 × 10,000 = {g(100 * 10000)}")
    res = 100 * brought
    vir = 100 * dv
    print(f"§1.8 memory: 100 × {g(brought)} KiB = {g(res)} KiB; a GiB is "
          f"1,024 × 1,024 = {g(GIB_IN_KIB)} KiB; {g(res)} / {g(GIB_IN_KIB)} = "
          f"{g(res / GIB_IN_KIB, 1)} GiB")
    mem = int(re.search(r"hw.memsize: (\d+)", raw("ch01-limits.txt")).group(1))
    print(f"§1.8 the Mac's memory (ch01-limits.txt): {g(mem)} bytes / "
          f"1,024^3 = {g(mem / KIB ** 3)} GiB")
    print(f"§1.8 addresses: 100 × {g(dv)} KiB = {g(vir)} KiB; / "
          f"{g(GIB_IN_KIB)} = {g(vir / GIB_IN_KIB, 1)} GiB; "
          f"{g(vir / GIB_IN_KIB, 1)} / 1,024 = {g(vir / TIB_IN_KIB, 2)} TiB")
    print(f"§1.8 in words: {g(dv)} KiB is about {g(dv / MILLION, 1)} million"
          f" (§1.7); {g(res)} KiB is about {g(res / MILLION, 1)} million; "
          f"{g(vir)} KiB is about {g(vir / 1e9, 1)} billion")
    print(f"§1.8 against the memory: {g(vir / GIB_IN_KIB, 1)} / 48 = "
          f"{g(vir / GIB_IN_KIB / 48, 1)} times")
    print(f"§1.8 starting them: 100 × {g(sp, 2)} ms = {g(100 * sp)} ms = "
          f"{g(100 * sp / 1000, 1)} s")
    print(f"§1.8 threads for a million phones: 1,000,000 + 2 = {g(MILLION + 2)}")
    print(f"§1.8 a small board: 100 callers / 30 pairs of cords = "
          f"{g(100 / 30, 1)} times too few")
    task, total = 12288, 61440
    print(f"§1.8 one process (kern.num_taskthreads, ch01-limits.txt): "
          f"{g(task)} threads, {g(task - 2)} of them phones")
    print(f"§1.8 1,000,000 / {g(task)} = {g(MILLION / task, 1)}: "
          f"a million is {g(MILLION / task, 1)} times one process's limit")
    print(f"§1.8 the whole Mac (kern.num_threads): {g(total)}; "
          f"1,000,000 / {g(total)} = {g(MILLION / total, 1)} times")

    if answers:
        print("-- answers --")
        hi, lo = divmod(2301, 256)
        print(f"§1.9 1: {hi} × 256 = {g(hi * 256)}, and {g(hi * 256)} + {lo} = "
              f"{g(hi * 256 + lo)}: the bytes {hi} and {lo} "
              f"(in hexadecimal {hi:02x} {lo:02x})")
        big = MILLION * 64
        print(f"§1.9 2: 1,000,000 × 64 KiB = {g(big)} KiB = "
              f"{g(big / GIB_IN_KIB, 1)} GiB, more than the Mac's 48 GiB")
        print(f"§1.9 3: 1,000,000 / {g(task - 2)} = "
              f"{g(MILLION / (task - 2), 1)}: {-(-MILLION // (task - 2))} servers")


if __name__ == "__main__":
    main()
