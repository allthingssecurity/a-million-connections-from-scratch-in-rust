#!/usr/bin/env python3
"""Chapter 6, "The alarm clock on the desk": every number the chapter works
out by hand, worked out again. Python's standard library only (3.9 or
newer), so that a bug in mela's Rust cannot both make a number and confirm
it.

    python3 ch06-the-alarm-clock/byhand.py             (from the code folder)
    python3 ch06-the-alarm-clock/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import math
import os
import re
import statistics
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
IDLE_MS = 10000          # the quiet timer in most of the chapter's runs
BITS, LEVELS = 6, 6      # mela's wheel: 6 levels of 2^6 = 64 slots, 1 ms
SPEAK_EVERY_S = 30       # lab-probe §2.5: one message a phone every 30 s
PHONES = 1000000         # the biggest bathing day
KERNEL_BYTES = 4225      # chapter 1: the kernel's bytes a connection


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


def have(name):
    return os.path.exists(os.path.join(RAW, name))


def heap_add(heap, due):
    """The heap of section 6.5, the way timer.rs builds it."""
    heap.append(due)
    i = len(heap) - 1
    while i > 0:
        parent = (i - 1) // 2
        if heap[parent] <= heap[i]:
            break
        heap[parent], heap[i] = heap[i], heap[parent]
        i = parent


def level_and_slot(due, now, bits=BITS, levels=LEVELS):
    """The wheel of section 6.6: the level from the highest bit in which
    due and now differ, the slot from due's digits at that level."""
    mask = (1 << bits) - 1
    differ = (due ^ now) | mask
    level = min((differ.bit_length() - 1) // bits, levels - 1)
    return level, (due >> (bits * level)) & mask


def wheel_wakes(due, now, bits=BITS, levels=LEVELS):
    """The times the wheel wakes for one timer: the start of its slot at
    each level it passes through, then the timer itself."""
    wakes = []
    while True:
        level, slot = level_and_slot(due, now, bits, levels)
        if level == 0:
            wakes.append(due)
            return wakes
        start = (due >> (bits * level)) << (bits * level)
        wakes.append(start)
        now = start


TIMERS = re.compile(r"^(list|heap|wheel), (\d+) timers: add ([\d.]+) \(([\d.]+) to "
                    r"([\d.]+)\) ns; cancel ([\d.]+) \(([\d.]+) to ([\d.]+)\) ns; fire "
                    r"([\d.]+) \(([\d.]+) to ([\d.]+)\) ns; bytes a timer by its own "
                    r"count ([\d.]+) .*; resident growth a timer ([\d.]+)", re.M)


def timers():
    out = {}
    for m in TIMERS.finditer(raw("ch06-timers.txt")):
        v = [float(x) for x in m.groups()[2:]]
        out[(m.group(1), int(m.group(2)))] = {
            "add": v[0], "add_lo": v[1], "add_hi": v[2], "cancel": v[3],
            "cancel_lo": v[4], "cancel_hi": v[5], "fire": v[6], "fire_lo": v[7],
            "fire_hi": v[8], "bytes": v[9], "grew": v[10]}
    return out


def main():
    answers = "--answers" in sys.argv[1:]

    # the opening: chapter 5's server and 999 silent phones
    if have("ch06-wall.txt"):
        t = raw("ch06-wall.txt")
        m = re.search(r"after (\d+) s, the server had hung up on (\d+) of (\d+)", t)
        zero = len(re.findall(r"a second: 0 wake-ups", t))
        print(f"§6.0 chapter 5's server: after {m.group(1)} s, hung up on {m.group(2)} of "
              f"{m.group(3)}; report lines with 0 wake-ups: {zero} (ch06-wall.txt)")
    print("§6.0 chapter 5's cap for a phone that stopped reading: 96,259 + 96,259 = "
          f"{96259 * 2:,} bytes, {96259 * 2 / 1e6:.2f} MB")

    # 6.1: the alarm clock
    last = [120, 2500, 3000]
    print(f"§6.1 three phones last heard at {', '.join(g(x) for x in last)} ms, a quiet timer of "
          f"{g(IDLE_MS)} ms: due at {', '.join(g(x + IDLE_MS) for x in last)} ms; the nearest "
          f"{g(min(last) + IDLE_MS)}")

    # 6.2: the wait ends at the nearest timer
    due, now = 10120, 125.4
    print(f"§6.2 the wait: {g(due)} − {now} = {g(due - now, 1)} ms, rounded up to "
          f"{math.ceil(due - now):,}; rounded down, {math.floor(due - now):,} ms ends "
          f"{g(due - now - math.floor(due - now), 1)} ms early")
    if have("ch06-nearest.txt"):
        t = raw("ch06-nearest.txt")
        runs = re.findall(r"^run \d+: (\d+) wake-ups, (\d+) of them with nothing lit; (\d+) phones",
                          t, re.M)
        print(f"§6.2 five runs: wake-ups {', '.join(r[0] for r in runs)}; with nothing lit "
              f"{', '.join(r[1] for r in runs)}; 2 accepts + 2 first lines + 2 timers = "
              f"{2 + 2 + 2} (ch06-nearest.txt)")
        late = [float(x) for x in re.findall(r"fired, ([\d.]+) ms after it was due", t)]
        allr = re.search(r"median ([\d.]+) ms, lowest ([\d.]+), highest ([\d.]+) \((\d+) timers\)", t)
        print(f"§6.2 phone 1 hung up on 10,001.67 ms after its line: 10,001.67 − 10,000 = "
              f"{10001.67 - 10000:.2f} ms late (ch06-nearest.txt)")
        print(f"§6.2 the timers fired late by: median {allr.group(1)} ms, lowest {allr.group(2)}, "
              f"highest {allr.group(3)}, {allr.group(4)} timers; the last run: "
              f"{', '.join(str(x) for x in late)} ms (ch06-nearest.txt)")
        last_run = t[t.index("## the last run: the server"):]
        waits = [(float(a), b) for a, b in re.findall(
            r"waited ([\d.]+) ms(?: \(timeout (\d+) ms\))?, \d+ lit", last_run)]
        ends = re.findall(r"^mela echo: ([\d.]+) s: wake-up", last_run, re.M)
        tos = [int(b) for _, b in waits if b]
        print(f"§6.2 the last run's timeouts: {', '.join(g(x) for x in tos)} ms (ch06-nearest.txt)")
        slept = sum(a for a, _ in waits)
        end = float(ends[-1]) * 1000
        print(f"§6.2 the last run slept {' + '.join(g(a, 3) for a, _ in waits)} = {g(slept, 3)} ms "
              f"of {g(end)} ms; awake {g(end - slept, 1)} ms")
        set_at = re.findall(r"^mela echo: ([\d.]+) s:   phone (\d): quiet timer set", last_run, re.M)
        a_last = max(float(s) for s, p in set_at if p == "1") * 1000
        b_last = max(float(s) for s, p in set_at if p == "2") * 1000
        print(f"§6.2 phone 1's timer due at about {g(a_last)} + {g(IDLE_MS)} = {g(a_last + IDLE_MS)} ms; "
              f"phone 2's at {g(b_last)} + {g(IDLE_MS)} = {g(b_last + IDLE_MS)}; "
              f"{g(a_last + IDLE_MS)} − {g(b_last)} = {g(a_last + IDLE_MS - b_last)} ms "
              f"(the log's timeout, in whole ms: {tos[2]:,})")
    if have("ch06-vm-nearest.txt"):
        t = raw("ch06-vm-nearest.txt")
        tos = re.findall(r"epoll_pwait\(\d+, .*?, 1024, (-?\d+), NULL, 8\) = (\d+)", t)
        print(f"§6.2 the VM, strace's epoll_pwait timeouts and returns: "
              f"{'; '.join(f'{a} -> {b}' for a, b in tos)} (ch06-vm-nearest.txt)")
        allr = re.search(r"median ([\d.]+) ms, lowest ([\d.]+), highest ([\d.]+) \((\d+) timers\)", t)
        if allr:
            print(f"§6.2 the VM's timers fired late by: median {allr.group(1)} ms, lowest "
                  f"{allr.group(2)}, highest {allr.group(3)} (ch06-vm-nearest.txt)")
        w = re.search(r"wake-up 5: epoll waited ([\d.]+) ms \(timeout (\d+) ms\), 0 lit", t)
        print(f"§6.2 the VM's last run, wake-up 5: waited {w.group(1)} ms on a timeout of {g(int(w.group(2)))}: "
              f"{float(w.group(1)) - int(w.group(2)):.1f} ms over (ch06-vm-nearest.txt)")
        print(f"§6.2 12 ms against a 10-second idle timeout: 12 / 10,000 = {12 / 10000} "
              f"({12 / 10000 * 100:.2f}%), about a thousandth")

    # 6.3: a phone that talks keeps its line
    if have("ch06-reset.txt"):
        t = raw("ch06-reset.txt")
        sets = len(re.findall(r"quiet timer set, due in 5000 ms", t))
        msgs = re.findall(r"^mela echo: ([\d.]+) s:   message (\d+) from phone 1", t, re.M)
        fired = re.search(r"^mela echo: ([\d.]+) s:   phone 1: nothing moved", t, re.M)
        lastm = float(msgs[-1][0])
        print(f"§6.3 {len(msgs)} lines, the quiet timer set {sets} times (1 at the call + {len(msgs)} "
              f"lines); the last line at {lastm} s, the timer fired at {fired.group(1)} s: "
              f"{fired.group(1)} − {lastm} = {float(fired.group(1)) - lastm:.3f} s (ch06-reset.txt)")
    per_s = PHONES / SPEAK_EVERY_S
    print(f"§6.3 a million phones, one message each every {SPEAK_EVERY_S} s: 1,000,000 / "
          f"{SPEAK_EVERY_S} = {g(per_s)} messages a second, each a reset: a cancel and an add")

    tm = timers() if have("ch06-timers.txt") else {}

    # 6.4: Karan's list
    print("§6.4 tiny: 7 tickets, a new one at 6 s goes after 5 s; the 3 after it (7, 8, 9) move "
          "one place")
    print("§6.4 tiny halving: 8 timers, 3 looks (8 -> 4 -> 2 -> 1); 16 timers, "
          f"{int(math.log2(16))} looks")
    for n in (10000, 100000, PHONES):
        print(f"§6.4 finding the place among {g(n)} by halving: {math.ceil(math.log2(n))} looks "
              f"(2^{math.ceil(math.log2(n))} = {g(2 ** math.ceil(math.log2(n)))})")
    print(f"§6.4 on average half the list moves: 1,000,000 / 2 = {g(PHONES // 2)} tickets × 24 bytes "
          f"= {g(PHONES // 2 * 24)} bytes, 12 MB")
    if tm:
        a = [tm[("list", n)]["add"] for n in (10000, 100000, PHONES)]
        c = [tm[("list", n)]["cancel"] for n in (10000, 100000, PHONES)]
        print(f"§6.4 the list's add: {', '.join(g(x, 1) for x in a)} ns; cancel "
              f"{', '.join(g(x, 1) for x in c)} ns (ch06-timers.txt)")
        print(f"§6.4 ten times the timers: {g(a[1], 1)} / {g(a[0], 1)} = {a[1] / a[0]:.1f}; "
              f"{g(a[2], 1)} / {g(a[1], 1)} = {a[2] / a[1]:.1f}")
        print(f"§6.4 at a million: add {g(a[2], 1)} ns = {g(a[2] / 1000, 1)} µs, about "
              f"{a[2] / 1e6:.2f} ms; cancel {g(c[2] / 1000, 1)} µs")
        reset = (a[2] + c[2]) / 1000
        print("§6.4 tiny: a job of 0.5 s, 4 times a second: 4 × 0.5 = 2 s of work a second, 2 cores' worth")
        print(f"§6.4 {g(per_s)} × {g(reset, 1)} µs = {g(per_s * reset)} µs, about "
              f"{per_s * reset / 1e6:.1f} million µs = {per_s * reset / 1e6:.1f} s a second: "
              f"{per_s * reset / 1e6:.1f} cores' worth")
        print(f"§6.4 a reset at a million: {g(c[2] / 1000, 2)} + {g(a[2] / 1000, 2)} = {g(reset, 2)}, "
              f"about {g(reset, 1)} µs; "
              f"{g(per_s)} a second × {g(reset, 1)} µs = {g(per_s * reset / 1e6, 1)} s of work every "
              f"second; one core does {g(1e6 / reset)} resets a second")
        f = [tm[("list", n)]["fire"] for n in (10000, 100000, PHONES)]
        print(f"§6.4 the list's fire: {', '.join(g(x, 1) for x in f)} ns (ch06-timers.txt)")

    # 6.5: the heap
    h = []
    for due in (5, 3, 8, 1, 9, 2, 7):
        heap_add(h, due)
    print(f"§6.5 the heap of 5, 3, 8, 1, 9, 2, 7 (seconds): {h}; below place 1: places 3 and 4 "
          f"({h[3]}, {h[4]}); below place 2: places 5 and 6 ({h[5]}, {h[6]})")
    print(f"§6.5 below place 1: {2 * 1 + 1} and {2 * 1 + 2}; below place 2: {2 * 2 + 1} and {2 * 2 + 2}; "
          f"above place 6: (6 − 1) / 2 = {(6 - 1) / 2}, rounded down {(6 - 1) // 2}")
    print(f"§6.5 tiny: rows of 1, 2, 4: 1 + 2 + 4 = 7 tickets in 3 rows; 4 rows: {1 + 2 + 4 + 8}; "
          f"20 rows: 2^20 − 1 = {g(2 ** 20 - 1)}")
    for n in (10000, 100000, PHONES):
        rows = math.ceil(math.log2(n + 1))
        print(f"§6.5 {g(n)} tickets: {rows} rows (2^{rows} = {g(2 ** rows)})")
    bottom = 2 ** 19
    print(f"§6.5 a full heap of 20 rows: the bottom row holds 2^19 = {g(bottom)} of {g(2 ** 20 - 1)}, "
          f"about half")
    if tm:
        for k in ("add", "cancel", "fire"):
            v = [tm[("heap", n)][k] for n in (10000, 100000, PHONES)]
            lo = [tm[("heap", n)][k + "_lo"] for n in (10000, 100000, PHONES)]
            hi = [tm[("heap", n)][k + "_hi"] for n in (10000, 100000, PHONES)]
            print(f"§6.5 the heap's {k}: {', '.join(f'{g(x, 1)} ({g(l, 1)} to {g(u, 1)})' for x, l, u in zip(v, lo, hi))} ns "
                  f"(ch06-timers.txt)")
        f = [tm[("heap", n)]["fire"] for n in (10000, PHONES)]
        print(f"§6.5 the heap's fire, a million against 10,000: {g(f[1], 1)} / {g(f[0], 1)} = "
              f"{f[1] / f[0]:.1f}")
        hr = tm[("heap", PHONES)]["add"] + tm[("heap", PHONES)]["cancel"]
        print(f"§6.5 a reset at a million: {g(tm[('heap', PHONES)]['cancel'], 1)} + "
              f"{g(tm[('heap', PHONES)]['add'], 1)} = {g(hr, 1)} ns; {g(per_s)} × {g(hr, 1)} ns = "
              f"{g(per_s * hr)} ns, about {per_s * hr / 1e6:.2f} million ns = "
              f"{g(per_s * hr / 1e6, 2)} ms of work a second; {g(per_s * hr / 1e6, 2)} / 1,000 = "
              f"{g(per_s * hr / 1e7, 2)}% of a core")

    # 6.6: the wheel
    print(f"§6.6 tiny wheel, 2 levels of 8, now 0: 5 -> {level_and_slot(5, 0, 3, 2)}; 13 = 1 × 8 + 5 -> "
          f"{level_and_slot(13, 0, 3, 2)}; 42 = 5 × 8 + 2 -> {level_and_slot(42, 0, 3, 2)}; "
          f"level 1 reaches 8 × 8 = 64 ms (0 to 63); wakes for 13: {wheel_wakes(13, 0, 3, 2)}")
    names = []
    slot_ms = 1
    for lv in range(LEVELS):
        reach = slot_ms * 64
        names.append(f"level {lv}: a slot {g(slot_ms)} ms, reaches {g(reach)} ms")
        slot_ms = reach
    print("§6.6 mela's wheel: " + "; ".join(names))
    print(f"§6.6 in words: 4,096 ms = {4096 / 1000:.1f} s; 262,144 ms = {262144 / 60000:.1f} min; "
          f"16,777,216 ms = {16777216 / 3600000:.1f} h; 1,073,741,824 ms = "
          f"{1073741824 / 86400000:.1f} days; 68,719,476,736 ms = "
          f"{68719476736 / (86400000 * 365.25):.1f} years")
    now, due = 118, 118 + IDLE_MS
    lv, sl = level_and_slot(due, now)
    print(f"§6.6 a phone silent from {now} ms, due {g(due)}: {g(due)} = {due // 4096} × 4,096 + "
          f"{g(due % 4096)}: level {lv}, slot {sl}; wakes at {', '.join(g(x) for x in wheel_wakes(due, now))} "
          f"ms ({g(due)} = {due // 64} × 64 + {due % 64}; {due // 64} × 64 = {g(due // 64 * 64)})")
    print(f"§6.6 in tens: 345 = 3 × 100 + 4 × 10 + 5 = {3 * 100 + 4 * 10 + 5}")
    for x in (due, now):
        print(f"§6.6 {g(x)} = {x // 4096} × 4,096 + {x % 4096 // 64} × 64 + {x % 64}: digits "
              f"{x // 4096}, {x % 4096 // 64}, {x % 64}")
    if tm:
        for k in ("add", "cancel", "fire"):
            v = [tm[("wheel", n)][k] for n in (10000, 100000, PHONES)]
            lo = [tm[("wheel", n)][k + "_lo"] for n in (10000, 100000, PHONES)]
            hi = [tm[("wheel", n)][k + "_hi"] for n in (10000, 100000, PHONES)]
            print(f"§6.6 the wheel's {k}: {', '.join(f'{g(x, 1)} ({g(l, 1)} to {g(u, 1)})' for x, l, u in zip(v, lo, hi))} ns "
                  f"(ch06-timers.txt)")
        moved = re.findall(r"wheel: fire the first 10000 .*?to (\d+) ms\): .*moved down a level: (\d+)",
                           raw("ch06-timers.txt"))
        print(f"§6.6 the wheel moved down a level, firing 10,000: "
              f"{', '.join(f'{g(int(m))} (to {g(int(t))} ms)' for t, m in moved)} (ch06-timers.txt)")
        wr = tm[("wheel", PHONES)]["add"] + tm[("wheel", PHONES)]["cancel"]
        print(f"§6.6 a reset at a million: {g(tm[('wheel', PHONES)]['cancel'], 1)} + "
              f"{g(tm[('wheel', PHONES)]['add'], 1)} = {g(wr, 1)} ns; {g(per_s)} × {g(wr, 1)} ns = "
              f"{g(per_s * wr)} ns, about {g(round(per_s * wr, -3))} ns = {g(per_s * wr / 1e6, 2)} ms a "
              f"second, {g(per_s * wr / 1e7, 2)}% of a core; against the heap's "
              f"{g(tm[('heap', PHONES)]['add'] + tm[('heap', PHONES)]['cancel'], 1)} ns: "
              f"{wr / (tm[('heap', PHONES)]['add'] + tm[('heap', PHONES)]['cancel']):.2f}, less than half")

    # 6.7: the table and the memory
    if tm:
        lr = (tm[("list", PHONES)]["add"] + tm[("list", PHONES)]["cancel"])
        hr = (tm[("heap", PHONES)]["add"] + tm[("heap", PHONES)]["cancel"])
        wr = (tm[("wheel", PHONES)]["add"] + tm[("wheel", PHONES)]["cancel"])
        print(f"§6.7 a reset at a million: list {g(lr, 1)} ns, heap {g(hr, 1)}, wheel {g(wr, 1)}; "
              f"list / heap = {g(lr / hr)}, list / wheel = {g(lr / wr)}, heap / wheel = {hr / wr:.1f}")
    print("§6.7 a list ticket: due, number, what: 3 × 8 = 24 bytes; a million: "
          f"{g(24 * PHONES)} bytes, 24 MB")
    print("§6.7 a heap timer: its place (8 + 4, rounded up to 16) and its slot (4 + 4 + 8 = 16): 32 bytes")
    print(f"§6.7 tiny: 5 timers in room for 8: 8 × 32 = {8 * 32} bytes, 256 / 5 = {256 / 5} a timer")
    for n in (10000, 100000, PHONES):
        cap = 1 << (n - 1).bit_length()
        print(f"§6.7 the heap at {g(n)}: room for {g(cap)} (the next power of two), {g(cap)} × 32 = "
              f"{g(cap * 32)} bytes, {g(cap * 32 / n, 1)} a timer")
    fixed = LEVELS * 64 * 4 + LEVELS * 8
    print(f"§6.7 a wheel timer: 8 + 8 + 4 + 4 + 4 + 1 + 1 = 30, rounded up to 32 bytes; the slots: "
          f"6 × 64 × 4 = {6 * 64 * 4:,} bytes, the busy marks 6 × 8 = 48: {g(fixed)} bytes for any "
          f"number of timers")
    for n in (10000, 100000, PHONES):
        cap = 1 << (n - 1).bit_length()
        print(f"§6.7 the wheel at {g(n)}: {g(cap)} × 32 + {g(fixed)} = {g(cap * 32 + fixed)} bytes, "
              f"{g((cap * 32 + fixed) / n, 1)} a timer")
    if tm:
        for k in ("list", "heap", "wheel"):
            v = [tm[(k, n)]["grew"] for n in (10000, 100000, PHONES)]
            print(f"§6.7 the {k}'s resident growth a timer: {', '.join(g(x, 1) for x in v)} bytes "
                  f"(ch06-timers.txt)")
    print(f"§6.7 a phone's timer against the kernel's bytes for its connection: 32 / {g(KERNEL_BYTES)} = "
          f"{32 / KERNEL_BYTES * 100:.2f}%")

    # 6.8: the two clocks
    if have("ch06-vm-clocks.txt"):
        t = raw("ch06-vm-clocks.txt")
        rows = re.findall(r"by the time of day (-?[\d.]+) s, by the monotonic clock ([\d.]+) s; the "
                          r"timer is due in (-?[\d.]+) s by the time of day, (-?[\d.]+) s", t)
        for k, r in enumerate(rows, 1):
            print(f"§6.8 second {k}: since the start {r[0]} s by the time of day, {r[1]} s by the "
                  f"monotonic clock; the 10 s timer due in {r[2]} s and {r[3]} s (ch06-vm-clocks.txt)")
        back = [r for r in rows if float(r[0]) < 0]
        after = [r for r in rows if float(r[0]) > 0 and float(r[1]) - float(r[0]) > 0.1]
        if back:
            b = back[0]
            print(f"§6.8 set back: {b[1]} − ({b[0]}) = {b[1]} + {b[0].lstrip('-')} = "
                  f"{float(b[1]) - float(b[0]):.3f} s apart; the time of day's timer due in 10 − ({b[0]}) = "
                  f"{10 - float(b[0]):.3f} s (the log: {b[2]}), the monotonic clock's in 10 − {b[1]} = "
                  f"{10 - float(b[1]):.3f} s (the log: {b[3]})")
        if after:
            a = after[0]
            print(f"§6.8 set forward again: {a[1]} − {a[0]} = {float(a[1]) - float(a[0]):.3f} s behind "
                  f"(date sets whole seconds)")

    # 6.9: mela 0.6.0
    if have("ch06-wheel.txt"):
        t = raw("ch06-wheel.txt")
        tos = [int(x) for x in re.findall(r"\(timeout (\d+) ms\)", t)]
        wk = re.findall(r"^mela echo: ([\d.]+) s: wake-up \d+: kqueue waited [\d.]+ ms \(timeout \d+ ms\), 0 lit",
                        t, re.M)
        set_at = re.findall(r"^mela echo: ([\d.]+) s:   phone 1: quiet timer set", t, re.M)
        s = round(float(set_at[-1]) * 1000)
        d = s + IDLE_MS
        print(f"§6.9 the wheel's slow motion: timeouts {', '.join(g(x) for x in tos)} ms; wakes with "
              f"nothing lit at {', '.join(wk)} s (ch06-wheel.txt)")
        print(f"§6.9 a phone heard at about {g(s)} ms: due {g(d)}; level and slot "
              f"{level_and_slot(d, s)}; wakes {', '.join(g(x) for x in wheel_wakes(d, s))} ms")
    if have("ch06-idle-10000.txt"):
        t = raw("ch06-idle-10000.txt")
        runs = re.findall(r"^run \d+: Chetan's count: after (\d+) s, the server had hung up on (\d+) of (\d+) "
                          r"lines; server: (\d+) held; .*?fired late by ([\d.]+) ms on average, at most "
                          r"([\d.]+) ms\); wake-ups in all (\d+), while every phone was on the line and silent "
                          r"(\d+); resident at the most (\d+) KiB", t, re.M)
        print(f"§6.9 9,999 silent phones, {len(runs)} runs: hung up on {', '.join(r[1] for r in runs)} of "
              f"{runs[0][2]}; timers left {', '.join(r[3] for r in runs)} (ch06-idle-10000.txt)")
        avg = [float(r[4]) for r in runs]
        top = [float(r[5]) for r in runs]
        wk = [int(r[6]) for r in runs]
        rss = [int(r[8]) for r in runs]
        print(f"§6.9 late on average {', '.join(str(x) for x in avg)}: median {statistics.median(avg)} ms; "
              f"at most {', '.join(str(x) for x in top)}: median {statistics.median(top)} ms")
        print(f"§6.9 wake-ups in all {', '.join(g(x) for x in wk)}: median {g(statistics.median(wk))}; "
              f"9,999 accepts + 9,999 first lines = {g(2 * 9999)}; the rest "
              f"{g(statistics.median(wk) - 2 * 9999)}")
        print(f"§6.9 resident at the most {', '.join(g(x) for x in rss)} KiB: median "
              f"{g(statistics.median(rss))} KiB; {g(statistics.median(rss))} / 1,024 = "
              f"{statistics.median(rss) / 1024:.1f} MiB")
    if have("ch06-vm-idle-10000.txt"):
        runs = re.findall(r"hung up on (\d+) of 9999 lines.*?fired late by ([\d.]+) ms on average, at most "
                          r"([\d.]+) ms\); wake-ups in all (\d+), while every phone was on the line and silent "
                          r"(\d+); resident at the most (\d+) KiB", raw("ch06-vm-idle-10000.txt"))
        print(f"§6.9 the VM, 9,999 silent phones: hung up on {', '.join(r[0] for r in runs)}; late on average "
              f"median {statistics.median(float(r[1]) for r in runs)} ms, at most median "
              f"{statistics.median(float(r[2]) for r in runs)} ms; wake-ups while silent "
              f"{', '.join(r[4] for r in runs)}; resident median {g(statistics.median(int(r[5]) for r in runs))} KiB "
              f"(ch06-vm-idle-10000.txt)")
    if have("ch06-stopped.txt"):
        t = raw("ch06-stopped.txt")
        full = re.search(r"^mela echo: ([\d.]+) s:   phone 1: queue full: no longer reading", t, re.M)
        fired = re.search(r"^mela echo: ([\d.]+) s:   phone 1: nothing moved for ([\d.]+) ms", t, re.M)
        print(f"§6.9 the phone that stopped reading: queue full at {full.group(1)} s, hung up at "
              f"{fired.group(1)} s: {float(fired.group(1)) - float(full.group(1)):.3f} s later "
              f"(ch06-stopped.txt)")

    # 6.10: the desk's retry
    print("§6.10 the retry timer doubles: 500, 1,000, 2,000, 4,000 ms; four copies cover "
          f"500 + 1,000 + 2,000 + 4,000 = {500 + 1000 + 2000 + 4000:,} ms")
    if have("ch06-retry.txt"):
        t = raw("ch06-retry.txt")
        paused = t[t.index("## the desk, the server paused"):]
        steps = re.findall(r": ([\d.]+) ms: (sent the announcement|no reply|reply|another reply)", paused)
        print(f"§6.10 the paused server: {'; '.join(f'{b} at {a} ms' for a, b in steps)} (ch06-retry.txt)")
        copies = [float(a) for a, b in steps if b in ("sent the announcement", "no reply")]
        print(f"§6.10 the copies went at {', '.join(g(x, 1) for x in copies)} ms: the gaps "
              f"{', '.join(g(b - a, 1) for a, b in zip(copies, copies[1:]))} ms")

    # 6.11: the register on disk
    if have("ch06-register.txt"):
        t = raw("ch06-register.txt")
        none = re.search(r"^none, all runs: the median of the medians ([\d.]+) ms \(([\d.]+) to ([\d.]+)\)", t, re.M)
        reg = re.search(r"^register, all runs: the median of the medians ([\d.]+) ms \(([\d.]+) to ([\d.]+)\)",
                        t, re.M)
        a, b = float(none.group(1)), float(reg.group(1))
        print(f"§6.11 the line back: {a} ms ({none.group(2)} to {none.group(3)}) without the register, "
              f"{b} ms ({reg.group(2)} to {reg.group(3)}) with it; {b} / {a} = {b / a:.1f} (ch06-register.txt)")
        print(f"§6.11 tiny: 1 ms a message: 1,000 / 1 = {g(1000 // 1)} a second; 4 ms: 1,000 / 4 = {1000 // 4}")
        print(f"§6.11 one loop that waits {b} ms for each message: 1,000 / {b} = {1000 / b:.0f} messages "
              f"a second, for every phone together")
        print(f"§6.11 the bathing day's {g(per_s)} messages a second would need {g(per_s)} × {b} ms = "
              f"{g(per_s * b / 1000, 1)} s of waiting every second")

    if answers:
        your_turn()


def your_turn():
    print("-- answers --")
    heard = [2300, 4000, 9500]
    print(f"1. last heard at {g(heard[-1])} ms, a quiet timer of {g(IDLE_MS)}: hung up at "
          f"{g(heard[-1])} + {g(IDLE_MS)} = {g(heard[-1] + IDLE_MS)} ms, {(heard[-1] + IDLE_MS) / 1000} s; "
          f"the timer was set {len(heard)} times")
    once_a_minute = PHONES / 60
    print(f"2. a million phones, one message a minute: 1,000,000 / 60 = {g(once_a_minute)} resets a "
          f"second; at 0.38 ms each, {g(once_a_minute)} × 0.38 ms = {g(once_a_minute * 0.38 / 1000, 1)} s "
          f"of work a second, {g(once_a_minute * 0.38 / 1000, 1)} cores")
    for due in (300, 5000, 70000):
        lv, sl = level_and_slot(due, 0)
        print(f"3. now 0, due {g(due)} ms: level {lv}, slot {sl} (the wheel wakes at "
              f"{', '.join(g(x) for x in wheel_wakes(due, 0))} ms)")


if __name__ == "__main__":
    main()
