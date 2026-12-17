#!/usr/bin/env python3
"""Chapter 13, "Loops you cannot see: Go, Java and Erlang": every number the
chapter works out by hand, worked out again. Python's standard library only
(3.9 or newer), so that a bug in mela's Rust cannot both make a number and
confirm it.

    python3 ch13-loops-you-cannot-see/byhand.py             (from the code folder)
    python3 ch13-loops-you-cannot-see/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
WORD = 8            # bytes in a word on a 64-bit machine (Erlang's wordsize)
STACK_MIN = 2048    # Go: runtime/stack.go, stackMin
ERL_NEW = 327       # Erlang: words in a newly spawned process
ERL_HEAP = 233      # Erlang: of which the heap (with the stack)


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


def run_one(text, name, n):
    """Run 1 of a crowd: resident KiB before and holding, threads before
    and holding."""
    m = re.search(re.escape(f"{name}, {n} phones, run 1: the server: ") +
                  r"resident (\d+) KiB before, (\d+) KiB holding them: "
                  r"(\d+) bytes a phone; threads (\d+) before, (\d+) holding",
                  text)
    return tuple(int(x) for x in m.groups()) if m else None


def go_said(text, n, when):
    """What Go's server said in run 1, 'before' or 'holding them': stacks,
    heap and heap objects, and from the system, in KiB."""
    m = re.search(re.escape(f"go, {n} phones, run 1: the server said, "
                            f"{when}: ") +
                  r"go echo: phones (\d+), goroutines (\d+), threads started "
                  r"(\d+); stacks (\d+) KiB, heap (\d+) KiB in (\d+) objects, "
                  r"from the system (\d+) KiB", text)
    return tuple(int(x) for x in m.groups()) if m else None


def tokio_future(text):
    m = re.search(r"a phone's future: (\d+) bytes", text)
    return int(m.group(1)) if m else None


def main():
    answers = "--answers" in sys.argv[1:]

    # 13.1: Go's memory a phone, run 1 on the Mac
    if have("ch13-hold.txt"):
        t = raw("ch13-hold.txt")
        r = run_one(t, "go", 10000)
        if r:
            base, held, per = r[0], r[1], r[2]
            print(f"§13.1 (ch13-hold.txt) Go: ({g(held)} - {g(base)}) × 1,024 "
                  f"/ 10,000 = {g((held - base) * 1024 / 10000)} bytes a "
                  f"phone (the run said {g(per)})")
        go = all_runs(t, "go, 10000 phones, memory a phone")
        tk = all_runs(t, "tokio, 10000 phones, memory a phone")
        if go and tk:
            print(f"§13.1 (ch13-hold.txt) Go / Tokio, the medians: "
                  f"{g(go[0])} / {g(tk[0])} = {go[0] / tk[0]:.1f} times")
        if go:
            print(f"§13.1 chapter 1's thread, 18,924 bytes / {g(go[0])} = "
                  f"{18924 / go[0]:.1f}: a goroutine phone is about a "
                  f"{'fifth' if 4.5 < 18924 / go[0] < 5.5 else 'part'} of "
                  f"a thread phone")

    # 13.2: three phones, two threads
    print("§13.2 three phones parked, one wait for all of them, one "
          "goroutine run for the one phone that spoke")

    # 13.4: Go's stacks and heap, before and holding, run 1 on the Mac
    if have("ch13-hold.txt"):
        t = raw("ch13-hold.txt")
        b = go_said(t, 10000, "before")
        h = go_said(t, 10000, "holding them")
        if b and h:
            st = (h[3] - b[3]) * 1024 / 10000
            hp = (h[4] - b[4]) * 1024 / 10000
            ob = (h[5] - b[5]) / 10000
            print(f"§13.4 (ch13-hold.txt) stacks: ({g(h[3])} - {g(b[3])}) × "
                  f"1,024 / 10,000 = {g(st)} bytes a phone "
                  f"(stackMin {g(STACK_MIN)})")
            print(f"§13.4 (ch13-hold.txt) heap: ({g(h[4])} - {g(b[4])}) × "
                  f"1,024 / 10,000 = {g(hp)} bytes a phone, in "
                  f"{ob:.1f} objects a phone")
            r = run_one(t, "go", 10000)
            if r:
                total = (r[1] - r[0]) * 1024 / 10000
                print(f"§13.4 the rest: {g(total)} - {g(st)} - {g(hp)} = "
                      f"{g(total - st - hp)} bytes a phone")

    # 13.4: where Go's threads were, by sample (the Mac)
    if have("ch13-sample.txt"):
        t = raw("ch13-sample.txt")
        rows = [tuple(int(x) for x in m) for m in
                re.findall(r"^thread \d+: kevent (\d+), read (\d+), write "
                           r"(\d+), asleep (\d+) \(usleep (\d+)\), of (\d+)",
                           t, re.M)]
        if rows:
            kq = [k + 1 for k, r in enumerate(rows) if r[0] > 0]
            rw = [k for k in kq if rows[k - 1][1] + rows[k - 1][2] > 0]
            idle = [k + 1 for k, r in enumerate(rows) if r[0] + r[1] + r[2] == 0]
            top = max(range(len(rows)), key=lambda k: rows[k][0])
            us = max(range(len(rows)), key=lambda k: rows[k][4])
            print(f"§13.4 (ch13-sample.txt) {len(kq)} of {len(rows)} threads in "
                  f"kevent at least once, {len(rw)} of them in read or write "
                  f"too; the most: thread {top + 1}, {rows[top][0]} of "
                  f"{rows[top][5]} samples; most in usleep: thread {us + 1} "
                  f"({rows[us][4]}); never in kevent, read or write: threads "
                  f"{', '.join(map(str, idle))}")

    # 13.5: Karan's register in Go
    if have("ch13-karan.txt"):
        t = raw("ch13-karan.txt")
        for n in (1, 10, 100, 1000):
            s = all_runs(t, f"{n} goroutines, the time for 2000 lines")
            th = all_runs(t, f"{n} goroutines, threads started")
            if s and th:
                print(f"§13.5 (ch13-karan.txt) {g(n)} goroutines: 2,000 / "
                      f"{s[0]:g} s = {g(2000 / s[0], 1)} lines a second; "
                      f"{g(th[0])} threads started")

    # 13.3, 13.6, 13.7: the calls while 5,000 phones sent 25,000 messages
    # (the lab VM, strace -c)
    if have("ch13-vm-calls.txt"):
        t = raw("ch13-vm-calls.txt")
        for name, label in (("desk", "mela desk"), ("go", "Go"), ("tokio", "Tokio"), ("nio", "Java NIO"),
                            ("virtual", "Java virtual"), ("erlang", "Erlang")):
            part = t.split(f"== {name}:")[1].split("\n== ")[0]
            m = re.search(r"^ *[\d.]+ +[\d.]+ +\d+ +(\d+) .*epoll_ctl$", part, re.M)
            ans = int(re.search(r"(\d+) answered", part).group(1))
            if m:
                ctl = int(m.group(1))
                print(f"§13.6 (ch13-vm-calls.txt) {label}: {g(ctl)} epoll_ctl for 5,000 phones and "
                      f"{g(ans)} messages: {ctl / ans:.2f} a message")

    # 13.7: a new Erlang process
    print(f"§13.7 a new Erlang process: {ERL_NEW} × {WORD} = "
          f"{g(ERL_NEW * WORD)} bytes; its heap (with its stack): "
          f"{ERL_HEAP} × {WORD} = {g(ERL_HEAP * WORD)} bytes")

    # 13.8: why a goroutine costs more than a Tokio task (the Mac)
    if have("ch13-hold.txt") and have("ch13-tokio.txt"):
        t = raw("ch13-hold.txt")
        fut = tokio_future(raw("ch13-tokio.txt"))
        go = all_runs(t, "go, 10000 phones, memory a phone")
        tk = all_runs(t, "tokio, 10000 phones, memory a phone")
        b = go_said(t, 10000, "before")
        h = go_said(t, 10000, "holding them")
        if fut and go and tk and b and h:
            st = (h[3] - b[3]) * 1024 / 10000
            print(f"§13.8 Tokio's future {fut} bytes; the Go stack / a Tokio "
                  f"phone: {g(st)} / {g(tk[0])} = {st / tk[0]:.1f}")
            print(f"§13.8 Go without its stack: {g(go[0])} - {g(st)} = "
                  f"{g(go[0] - st)} bytes, against Tokio's {g(tk[0])}")

    # 13.8: the threads each server had while 1,000 phones were busy (the
    # Mac), the median of the five runs and their range
    if have("ch13-side.txt"):
        t = raw("ch13-side.txt")
        for k in ("desk", "go", "tokio"):
            n = sorted(int(x) for x in re.findall(
                re.escape(k) + r", run \d+: The server, busy: .*?; (\d+) threads", t))
            if len(n) >= 3:
                print(f"§13.8 (ch13-side.txt) {k}, busy: threads in the five runs "
                      f"{', '.join(str(x) for x in n)}; the median {n[len(n) // 2]}")

    # 13.8: a lakh of phones in the lab VM, chapter 13's servers and
    # chapter 12's runtimes
    if have("ch13-vm-side.txt"):
        t = raw("ch13-vm-side.txt")
        t12 = raw("ch12-vm-side.txt") if have("ch12-vm-side.txt") else ""
        rows = [(k, t) for k in ("desk", "tokio", "nio", "virtual", "go", "erlang")] + \
               [(k, t12) for k in ("node", "uvloop", "asyncio") if t12]
        for k, text in rows:
            mem = all_runs(text, f"{k}: the server's own memory a quiet phone")
            cpu = all_runs(text, f"{k}: busy, the server's CPU")
            m = re.search(re.escape(k) + r": busy, \d+ phones, messages a second, all runs: the median of the "
                          r"runs ([\d.]+)", text)
            if mem and cpu and m:
                rate = float(m.group(1))
                print(f"§13.8 (VM) {k}: {g(mem[0])} bytes × 100,000 = {mem[0] * 100000 / 1048576:,.0f} MiB, "
                      f"a million {mem[0] * 1e6 / 1073741824:.1f} GiB; busy {cpu[0] / 100:.3f} cores for "
                      f"{g(rate, 1)} a second: {cpu[0] / 100 * 1e6 / rate:.1f} µs of CPU a message")
                if k == "go":
                    r1 = round(cpu[0] / 100, 1)
                    print(f"§13.8 (VM) go, with the table's rounded {r1} cores: {r1} × 1,000,000 / "
                          f"{g(rate, 1)} = {r1 * 1e6 / rate:.1f} µs")
        go = all_runs(t, "go: the server's own memory a quiet phone")
        tk = all_runs(t, "tokio: the server's own memory a quiet phone")
        if go and tk:
            print(f"§13.8 (VM) Go / Tokio: {g(go[0])} / {g(tk[0])} = {go[0] / tk[0]:.1f} times")
        m = re.search(r"erlang, run 1: the server said at the end: erlang echo: processes (\d+), ports (\d+), "
                      r"schedulers (\d+); memory (\d+) KiB, of which processes (\d+) KiB", t)
        if m:
            procs, kib = int(m.group(1)), int(m.group(5))
            print(f"§13.8 (VM) Erlang's processes: {g(kib)} × 1,024 / {g(procs)} = "
                  f"{g(kib * 1024 / procs)} bytes a process (a new one: {g(ERL_NEW * WORD)})")

    if not answers:
        return
    print("-- answers --")
    n = 100000
    print(f"Your turn 1: {g(n)} × {ERL_NEW} × {WORD} = "
          f"{g(n * ERL_NEW * WORD)} bytes, "
          f"{n * ERL_NEW * WORD / 1048576:.1f} MiB")
    m = 1000000
    print(f"Your turn 2: {g(m)} × {g(STACK_MIN)} = {g(m * STACK_MIN)} bytes, "
          f"{m * STACK_MIN / 1073741824:.2f} GiB")
    print(f"Your turn 3: Go: 100 (one a phone, for its whole life); one shot "
          f"before every wait: 100 × 1,000 = {g(100 * 1000)}")


if __name__ == "__main__":
    main()
