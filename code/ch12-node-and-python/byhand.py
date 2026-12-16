#!/usr/bin/env python3
"""Chapter 12, "Node and Python": every number the chapter works out by hand,
worked out again. Python's standard library only (3.9 or newer), so that a
bug in mela's Rust cannot both make a number and confirm it.

    python3 ch12-node-and-python/byhand.py             (from the code folder)
    python3 ch12-node-and-python/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet.
"""
import math
import os
import re
import struct
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
# Gudiya's announcement, as every phone of Chetan's sends it (chapter 5's
# frame: 4 bytes of length, then the text).
GUDIYA = ("Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at "
          "the khoya-paaya tent.\n")
WHO = ("mela", "node", "asyncio", "uvloop")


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


def held(text, who, per_phone):
    """The run whose bytes a phone is the median: its KiB before the first
    call, with the quiet phones, and the phones."""
    for m in re.finditer(re.escape(who) + r", run \d+: The server held: "
                         r"(\d+) KiB before the first call, (\d+) KiB with "
                         r"(\d+) quiet phones: (-?\d+) bytes a phone", text):
        b, q, n, p = (int(x) for x in m.groups())
        if p == round(per_phone):
            return b, q, n
    return None


def side(name, phones):
    """§12.8's table, worked from one results file."""
    t = raw(name)
    mem = {}
    for who in WHO:
        k = all_runs(t, f"{who}: the server's own memory a quiet phone")
        if not k:
            continue
        mem[who] = k[0]
        h = held(t, who, k[0])
        if h:
            b, q, n = h
            print(f"§12.8 ({name}) {who}: ({g(q)} - {g(b)}) KiB × 1,024 / "
                  f"{g(n)} phones = {g((q - b) * 1024 / n)} bytes a phone")
        print(f"§12.8 {who}: {g(k[0])} bytes × {g(phones)} phones = "
              f"{g(k[0] * phones / 1048576, 1)} MiB; × a million = "
              f"{g(k[0] * 1e6 / 1073741824, 2)} GiB")
    if "mela" in mem:
        for who in WHO[1:]:
            if who in mem:
                print(f"§12.8 {who} / mela: {g(mem[who])} / {g(mem['mela'])}"
                      f" = {mem[who] / mem['mela']:.1f} times")
    ra = {}
    for who in ("asyncio", "uvloop"):
        m = re.search(re.escape(who) + r": busy, \d+ phones, messages a "
                      r"second, all runs: the median of the runs ([\d.]+)", t)
        if m:
            ra[who] = float(m.group(1))
    if len(ra) == 2 and "asyncio" in mem and "uvloop" in mem:
        print(f"§12.8 uvloop against asyncio: {g(ra['uvloop'], 1)} / "
              f"{g(ra['asyncio'], 1)} = {ra['uvloop'] / ra['asyncio']:.2f} "
              f"times the messages; {g(mem['uvloop'])} / "
              f"{g(mem['asyncio'])} = {mem['uvloop'] / mem['asyncio']:.2f} "
              f"times the memory a phone")
    for who in WHO:
        m = re.search(re.escape(who) + r": steady, \d+ messages every "
                      r"(\d+) ms, the server's CPU, all runs: the median "
                      r"of the runs ([\d.]+)", t)
        if m:
            c = (float(m.group(2)),)
            rate = phones / (int(m.group(1)) / 1000)
            print(f"§12.8 {who}, steady: {c[0]:g}% of a core / {g(rate)} "
                  f"messages a second = {c[0] / 100 / rate * 1e6:.1f} µs of "
                  f"the core a message")
    for who in WHO:
        m = re.search(re.escape(who) + r": busy, (\d+) phones, messages a "
                      r"second, all runs: the median of the runs ([\d.]+)", t)
        p50 = all_runs(t, f"{who}: busy, each back in, median")
        cpu = all_runs(t, f"{who}: busy, the server's CPU")
        if m and p50 and cpu:
            n, rate = int(m.group(1)), float(m.group(2))
            print(f"§12.8 {who}, busy at {cpu[0]:g}% of a core: 1 second / "
                  f"{g(rate, 1)} = {1e6 / rate:.1f} µs a message; "
                  f"chapter 8's rule: {g(n)} phones / {g(rate, 1)} a second "
                  f"= {n / rate * 1000:.1f} ms (measured median "
                  f"{p50[0]:g} ms)")


def main():
    answers = "--answers" in sys.argv[1:]

    # §12.2: the phases, by their times.
    if have("ch12-phases.txt"):
        t = raw("ch12-phases.txt")
        ck = float(re.search(r"^check: .* at ([\d.]+) ms", t, re.M).group(1))
        tm = float(re.search(r"^timers: .* at ([\d.]+) ms", t, re.M).group(1))
        print(f"§12.2 (ch12-phases.txt) the timer after setImmediate: "
              f"{tm:.3f} - {ck:.3f} = {tm - ck:.3f} ms")

    # §12.3: jobs and threads.
    for threads in (4, 8, 10):
        rounds = math.ceil(8 / threads)
        ahead = 8 // threads if threads <= 8 else 0
        print(f"§12.3 8 hashes on {threads} threads: 8 / {threads} = "
              f"{8 / threads:g}, so {rounds} round(s); the file read and the "
              f"name lookup wait behind {ahead} round(s) of hashes")
    if have("ch12-pool.txt"):
        t = raw("ch12-pool.txt")
        parts = t.split("UV_THREADPOOL_SIZE=")
        for p in parts[1:]:
            size = p.split()[0].strip(":")
            done = [float(x) for x in re.findall(
                r"^\s*([\d.]+) ms  crypto.pbkdf2 \d done", p, re.M)]
            fs = re.search(r"^\s*([\d.]+) ms  fs.readFile done", p, re.M)
            if done and fs:
                print(f"§12.3 (ch12-pool.txt) pool {size}: the first hash "
                      f"done at {min(done):g} ms, the last at {max(done):g}; "
                      f"the file read at {float(fs.group(1)):g} ms")

    msg = struct.pack("!I", len(GUDIYA)) + GUDIYA.encode()
    print(f"§12.4 Gudiya's message: 4 bytes of length + {len(GUDIYA)} of text"
          f" (with its newline) = {len(msg)} bytes; the length {len(GUDIYA)} "
          f"is 0x{len(GUDIYA):02x}, the letter '{chr(len(GUDIYA))}', so strace"
          f" shows \\0\\0\\0{chr(len(GUDIYA))}")

    # §12.4: the trip's times, from strace's clock (Figure 12.2).
    if have("ch12-vm-trace.txt"):
        node = raw("ch12-vm-trace.txt").split("== node:")[1].split("== ")[0]

        def at(pat):
            m = re.search(r"\d\d:\d\d:(\d\d\.\d+) " + pat, node)
            return float(m.group(1))
        t0 = at(r"accept4\(")
        steps = [("the batched add", r"io_uring_enter"),
                 ("epoll_pwait, line 22 lit", r"epoll_pwait\(.*= 1"),
                 ("read 92", r"read\(22, .*= 92"), ("write 92", r"write\(22")]
        print("§12.4 (ch12-vm-trace.txt) after the accept4: " + "; ".join(
            f"{name} at {at(p) - t0:.6f} - 0 = {(at(p) - t0) * 1000:.2f} ms"
            for name, p in steps))

    if have("ch12-vm-job.txt"):
        t = raw("ch12-vm-job.txt")
        clones = [float(x) for x in re.findall(
            r"^loop +\d\d:\d\d:(\d\d\.\d+) clone3", t, re.M)]
        sleep = float(re.search(r"^loop +\d\d:\d\d:(\d\d\.\d+) "
                                r"epoll_pwait\(\d+ <unfinished", t,
                                re.M).group(1))
        wrote = float(re.search(r"^worker 1 +\d\d:\d\d:(\d\d\.\d+) write", t,
                                re.M).group(1))
        woke = float(re.search(r"^loop +\d\d:\d\d:(\d\d\.\d+) <\.\.\. "
                               r"epoll_pwait resumed", t, re.M).group(1))
        took = (clones[-1] - clones[0]) * 1000
        print(f"§12.4 (ch12-vm-job.txt) four clone3 in {took:.2f} ms; the "
              f"loop asleep from {sleep:.6f}, worker 1's write at "
              f"{wrote:.6f}: {(wrote - sleep) * 1000:.0f} ms; the loop awake "
              f"{(woke - wrote) * 1000:.3f} ms after the write")
    if have("ch12-vm-trace.txt"):
        py = raw("ch12-vm-trace.txt").split("== asyncio:")[1].split("== ")[0]
        a = float(re.search(r"\d\d:\d\d:(\d\d\.\d+) accept4\(", py).group(1))
        w = float(re.search(r"\d\d:\d\d:(\d\d\.\d+) sendto\(", py).group(1))
        print(f"§12.5 (ch12-vm-trace.txt) asyncio: the sendto "
              f"{(w - a) * 1000:.2f} ms after the accept4")

    # §12.7: what holds the loop.
    for name in ("ch12-block.txt", "ch12-vm-block.txt"):
        if not have(name):
            continue
        t = raw(name)
        hold = {k: all_runs(t, f"{k}: the slowest ping") for k in
                ("none", "hash", "json", "pool", "hash64")}
        if hold["hash"] and hold["none"]:
            h = hold["hash"][0]
            print(f"§12.7 ({name}) a hash on the loop: the slowest ping "
                  f"{h:g} ms, against {hold['none'][0]:g} with nothing asked:"
                  f" {h / hold['none'][0]:.0f} times as long")
            hs = [float(x) for x in re.findall(
                r"^hash, run \d+: the asking phone: \d+ more lines, each back "
                r"in: median ([\d.]+) ms", t, re.M)]
            if hs:
                one = sorted(hs)[len(hs) // 2]
                r = round(one)
                print(f"§12.7 one hash: the asking phone's median {one:g} ms, "
                      f"about {r} ms; 4 a second × {r} ms = {4 * r} ms of each"
                      f" second, {4 * r / 10:g}%; {r} / 10 ms between pings "
                      f"= {r / 10:g} pings held each time")
        asks = [float(x) for x in re.findall(
            r"^json, run \d+: the asking phone: \d+ more lines, each back in: "
            r"median ([\d.]+) ms", t, re.M)]
        if hold["json"] and asks:
            p = sorted(asks)[len(asks) // 2]
            print(f"§12.7 ({name}) a parse of 31,888,891 bytes: the asking "
                  f"phone's median {p:g} ms, the slowest ping "
                  f"{hold['json'][0]:g} ms: {hold['json'][0] - p:.0f} ms more "
                  f"than the parse; 31,888,891 bytes / {p:g} ms = "
                  f"{31888891 / p / 1000:.0f} MB a second")
        if hold["pool"]:
            print(f"§12.7 ({name}) the same hash in the back room: slowest "
                  f"ping {hold['pool'][0]:g} ms")
        if hold["hash64"]:
            print(f"§12.7 ({name}) Karan's 64 threads: slowest ping "
                  f"{hold['hash64'][0]:g} ms")

    # §12.8: side by side.
    if have("ch12-side.txt"):
        side("ch12-side.txt", 10_000)
    if have("ch12-vm-side.txt"):
        side("ch12-vm-side.txt", 100_000)

    if not answers:
        return
    print("-- answers --")
    print(f"Your turn 1: 12 file reads, 4 threads: {math.ceil(12 / 4)} rounds "
          f"× 30 ms = {math.ceil(12 / 4) * 30} ms for the last; with 12 "
          f"threads, one round, 30 ms")
    for who, b in (("Node", 1_750), ("asyncio", 6_277)):
        print(f"Your turn 2: {who}: 50,000 × {g(b)} bytes = "
              f"{g(50_000 * b)} bytes = {50_000 * b / 1048576:.0f} MiB")
    print("Your turn 3: 5 × 40 ms = 200 ms of each second, 20%; a ping waits "
          "at most 40 ms, behind one hash")


if __name__ == "__main__":
    main()
