#!/usr/bin/env python3
"""Chapter 15, "Every core (many loops)": every number the chapter works out
by hand, worked out again. Python's standard library only (3.9 or newer), so
that a bug in mela's Rust cannot both make a number and confirm it.

    python3 ch15-every-core/byhand.py             (from the code folder)
    python3 ch15-every-core/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet.
"""
import math
import os
import re
import sys
from fractions import Fraction

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
N = 4  # loops, and shards, in every run of the chapter


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def pct(f, d=1):
    return f"{100 * float(f):.{d}f}%"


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


def owner(ident, shards):
    """The shard that owns an id: the remainder after dividing by shards."""
    return ident % shards


def main():
    answers = "--answers" in sys.argv[1:]

    # §15.1: one loop is full; how many loops 100,000 phones need.
    if have("ch11-vm-busy.txt") and have("ch11-busy.txt"):
        mac = all_runs(raw("ch11-busy.txt"),
                       "1000 busy phones, queries a second")[0]
        vm = all_runs(raw("ch11-vm-busy.txt"),
                      "1000 busy phones, queries a second")[0]
        print(f"§15.1 one loop full (ch11-busy.txt, ch11-vm-busy.txt): the "
              f"Mac {g(mac, 1)}, the VM {g(vm, 1)} queries a second")
        need = 100_000 / vm
        print(f"§15.1 100,000 phones, one query a second each: 100,000 / "
              f"{g(vm, 1)} = {need:.2f}, so at least {math.ceil(need)} loops")
        print(f"§15.1 on {N} loops: 100,000 / {N} = {g(100_000 / N)} queries "
              f"a second each, {pct(100_000 / N / vm, 0)} of one full loop")
    if have("ch11-vm-ladder.txt"):
        got = all_runs(raw("ch11-vm-ladder.txt"),
                       "100000 phones, queries a second")[0]
        print(f"§15.1 chapter 11's one loop, 100,000 phones (ch11-vm-ladder."
              f"txt): {g(got, 1)} answered a second, "
              f"{g(100_000 - got, 1)} a second short")

    # §15.2: the herd, by hand: 4 loops share one listener.
    print(f"§15.2 one call, {N} loops woken, 1 takes it: {N - 1} wake-ups "
          f"find nothing; 100 calls one at a time: {100 * N} wake-ups, "
          f"{100 * (N - 1)} for nothing")
    if have("ch15-herd.txt"):
        t = raw("ch15-herd.txt")
        for how in ("shared", "exclusive", "reuseport", "hand"):
            w = all_runs(t, f"{how}, 10000 phones, wake-ups of a listener "
                            f"per call taken")
            e = all_runs(t, f"{how}, 10000 phones, wake-ups that found "
                            f"nothing per call taken")
            m = all_runs(t, f"{how}, 10000 phones, the busiest loop's share "
                            f"of the phones")
            if w:
                print(f"§15.2 {how}, 10,000 phones (ch15-herd.txt): "
                      f"{w[0]:.3f} wake-ups a call, {e[0]:.3f} for nothing; "
                      f"per 1,000 calls {g(1000 * w[0])} and "
                      f"{g(1000 * e[0])}; the busiest loop "
                      f"{m[0]:.1f}% (even: {100 / N:.0f}%)")

    # §15.4: more loops on the Mac; like for like with Netty in the VM.
    if have("ch15-more.txt"):
        t = raw("ch15-more.txt")
        one = all_runs(t, "1 loops, answers a second")[0]
        two = all_runs(t, "2 loops, answers a second")[0]
        print(f"§15.4 the Mac (ch15-more.txt): 2 loops / 1 loop = {g(two, 0)}"
              f" / {g(one, 0)} = {two / one:.2f}")
    print(f"§15.4 chapter 14, CPU a message: 3.4 cores × 1,000,000 / "
          f"582,870.3 = {3.4e6 / 582870.3:.1f} µs (Netty); 1.0 × 1,000,000 / "
          f"108,718.6 = {1e6 / 108718.6:.1f} µs (mela, one loop)")
    if have("ch15-vm-like.txt"):
        t = raw("ch15-vm-like.txt")
        for name in ("hand", "reuseport", "short", "netty"):
            rate = re.findall(rf"^{name}, run \d+: .*busy, for .*answered "
                              rf"\(([\d.]+) a second\)", t, re.M)
            cpu = re.findall(rf"^{name}, run \d+: The server, busy: .*\(([\d.]+) "
                             rf"CPU-seconds in 10 s\)", t, re.M)
            us = sorted(float(c) * 1e6 / (float(r) * 10)
                        for r, c in zip(rate, cpu))
            if us:
                print(f"§15.4 {name} (ch15-vm-like.txt): CPU-seconds / "
                      f"messages, each run: "
                      + ", ".join(f"{u:.1f}" for u in us)
                      + f" µs; the middle one {us[len(us) // 2]:.1f} µs")
    if have("ch15-vm-like-calls.txt"):
        t = raw("ch15-vm-like-calls.txt")
        for name in ("desk1", "hand", "short", "netty"):
            m = re.search(rf"== {name}: (\d+) messages.*?\ntotal +(\d+) calls"
                          rf".*?; (\d+) of them", t, re.S)
            if m:
                msgs, calls, errs = (int(x) for x in m.groups())
                print(f"§15.4 {name} (ch15-vm-like-calls.txt): {g(calls)} "
                      f"calls / {g(msgs)} messages = {calls / msgs:.3f} a "
                      f"message")

    # §15.5: where the hash puts the busy phones.
    apart = Fraction(math.factorial(N), N ** N)
    print(f"§15.5 {N} busy phones, {N} loops, each phone's loop by chance: "
          f"{N}^{N} = {N ** N} ways; all apart in {N}! = "
          f"{math.factorial(N)} of them: {math.factorial(N)}/{N ** N} = "
          f"{pct(apart)}; some loop has two or more: {pct(1 - apart)}")
    idle = N * Fraction(N - 1, N) ** N
    print(f"§15.5 a loop with no busy phone: ({N - 1}/{N})^{N} = "
          f"{(N - 1) ** N}/{N ** N} = {pct(Fraction(N - 1, N) ** N)}; on "
          f"average {N} × that = {float(idle):.2f} loops idle")
    print(f"§15.5 two busy phones, one loop: each gets half; the pair "
          f"together no more than one loop gives one phone")

    if have("ch15-steal.txt"):
        t = raw("ch15-steal.txt")
        sh = all_runs(t, "uneven, shared, the busy phones' answers a second")
        tk = all_runs(t, "uneven, tokio, the busy phones' answers a second")
        print(f"§15.6 uneven (ch15-steal.txt): Tokio / mela shared = "
              f"{g(tk[0], 1)} / {g(sh[0], 1)} = {tk[0] / sh[0]:.2f}; the "
              f"lucky run / the median = {g(sh[2], 1)} / {g(sh[0], 1)} = "
              f"{sh[2] / sh[0]:.2f}")

    # §15.11: the database four ways.
    if have("ch15-busy.txt"):
        t = raw("ch15-busy.txt")
        for w in ("shards", "aware"):
            q = all_runs(t, f"busy, reads 50%, {w}, 1000 phones, queries a "
                            f"second")[0]
            per = all_runs(t, f"busy, reads 50%, {w}, 1000 phones, writes a "
                              f"sync")[0]
            print(f"§15.11 the Mac, {w} (ch15-busy.txt): {g(q, 1)} / 2 = "
                  f"{g(q / 2)} inserts a second / {per} a sync = "
                  f"{q / 2 / per:.0f} syncs a second")
        for w in ("shards", "one"):
            q = all_runs(t, f"busy, reads 50%, {w}, 10000 phones, queries a "
                            f"second")[0]
            per = all_runs(t, f"busy, reads 50%, {w}, 10000 phones, writes a "
                              f"sync")[0]
            print(f"§15.11 the Mac, {w}, 10,000 phones (ch15-busy.txt): "
                  f"{g(q, 1)} / 2 = {g(q / 2)} inserts a second / {per} a "
                  f"sync = {q / 2 / per:.0f} syncs a second")
    if have("ch15-vm-busy.txt"):
        t = raw("ch15-vm-busy.txt")
        one = all_runs(t, "busy, reads 50%, one, 1000 phones, queries a "
                          "second")[0]
        for w in ("shards", "aware", "locked"):
            q = all_runs(t, f"busy, reads 50%, {w}, 1000 phones, queries a "
                            f"second")[0]
            print(f"§15.11 the lab VM, {w} (ch15-vm-busy.txt): {g(q, 1)} / "
                  f"{g(one, 1)} = {q / one:.2f} times one loop")
        m = re.search(r"locked, 1000 phones, run 1: .*taken (\d+), found held "
                      r"by another loop (\d+)", t)
        if m:
            took, held = (int(x) for x in m.groups())
            print(f"§15.11 the lock: {g(held)} of {g(took)} takes found it "
                  f"held, one in {took / held:.1f}")

    # §15.7, §15.8: which shard owns an id.
    ident = 4117
    print(f"§15.7 id {g(ident)}: {g(ident)} = {g(ident // N)} × {N} + "
          f"{ident % N}, so shard {owner(ident, N)}")
    print(f"§15.7 ids 1 to 8 on {N} shards: "
          + ", ".join(f"{i}→{owner(i, N)}" for i in range(1, 9)))
    wrong = Fraction(N - 1, N)
    print(f"§15.8 a phone on a shard chosen by the call, not by the id: "
          f"{N - 1} in {N} queries land on a shard that does not own the "
          f"id ({pct(wrong, 0)})")
    print(f"§15.8 each of those: 2 messages through the lanes (the question "
          f"and the answer); 40,000 queries a second: {g(40000 * wrong)} "
          f"sent on, {g(2 * 40000 * wrong)} messages a second")

    # §15.9: shard-aware.
    print(f"§15.9 shard-aware: phone k calls shard k mod {N} on port "
          f"2360 + k mod {N} and asks only for ids that shard owns: 0 sent "
          f"on")

    if answers:
        print("-- answers --")
        p = Fraction(1, 8)
        print(f"1. 8 loops, 2 busy phones: the second lands on the first's "
              f"loop in 1 of 8 ways: {pct(p)}; apart: {pct(1 - p)}")
        i = 1_000_003
        print(f"2. id {g(i)} on 6 shards: {g(i)} = {g(i // 6)} × 6 + "
              f"{i % 6}: shard {owner(i, 6)}")
        q = 60_000
        print(f"3. 6 shards, phones calling any shard, {g(q)} queries a "
              f"second: 5 in 6 sent on: {g(q * 5 // 6)} a second, "
              f"{g(2 * q * 5 // 6)} messages through the lanes a second; "
              f"shard-aware: 0")


if __name__ == "__main__":
    main()
