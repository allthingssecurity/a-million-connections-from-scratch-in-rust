#!/usr/bin/env python3
"""Chapter 17, "What goes wrong, and the close": every number the chapter
works out by hand, worked out again. Python's standard library only (3.9 or
newer), so that a bug in mela's Rust cannot both make a number and confirm
it.

    python3 ch17-what-goes-wrong/byhand.py             (from the code folder)
    python3 ch17-what-goes-wrong/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
PHONES = 10_000       # the Mac's runs
CALM_MS = 2000        # the calm run: a question from each phone every 2 s
OVER_MS = 500         # the overload: every 500 ms
SECONDS = 20          # the phones ask for 20 s
PATIENCE_MS = 2000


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


def line_after(arrive, answer, minutes):
    """A desk: people in line after some minutes, and the wait of the next."""
    grows = arrive - answer
    line = grows * minutes
    return grows, line, line / answer


def main():
    answers = "--answers" in sys.argv[1:]

    # §17.1: the desk, by hand.
    for minutes in (10, 60):
        grows, line, wait = line_after(6, 4, minutes)
        print(f"§17.1 6 arrive a minute, 4 answered: the line grows by "
              f"6 - 4 = {grows} a minute; after {minutes} minutes {line} in "
              f"line, the next waits {line} / 4 = {wait:g} minutes")

    # §17.2: what the phones ask.
    calm = PHONES * 1000 // CALM_MS
    over = PHONES * 1000 // OVER_MS
    print(f"§17.2 calm: {g(PHONES)} phones, one question every "
          f"{CALM_MS / 1000:g} s: {g(PHONES)} / {CALM_MS / 1000:g} = "
          f"{g(calm)} a second")
    cap = None
    if have("ch17-capacity.txt"):
        cap = all_runs(raw("ch17-capacity.txt"),
                       "busy, one loop, --work 1500, answered")[0]
        print(f"§17.2 one loop, busy (ch17-capacity.txt): {g(cap, 1)} a "
              f"second; the calm run asks {g(calm)} / {g(cap, 1)} = "
              f"{100 * calm / cap:.0f}% of it")
        print(f"§17.3 the overload: {g(PHONES)} / {OVER_MS / 1000:g} = "
              f"{g(over)} a second, {over / cap:.2f} times what the loop "
              f"answers")

    # §17.3: where the questions wait: the kernel's rooms, from netstat.
    if have("ch17-queue.txt"):
        m = re.search(r"^none, 10 s in: (\d+) lines; (\d+) with bytes waiting; "
                      r"Recv-Q added up: (\d+) bytes", raw("ch17-queue.txt"),
                      re.M)
        if m:
            lines, rq = int(m.group(1)), int(m.group(3))
            # One question as it travels: PostgreSQL's Query message, 'Q',
            # four bytes of length, the SQL with the deadline comment, and a
            # zero byte (chapter 11). A five-digit id, a 13-digit deadline.
            tail = " /*deadline='1797823462123'*/"
            notice = ("Gudiya, 5 years, red frock, lost near ghat 3. Her "
                      "mother waits at the khoya-paaya tent.")
            read = 6 + len("SELECT * FROM notices WHERE id = 12345" + tail)
            ins = 6 + len(f"INSERT INTO notices VALUES (12345, '{notice}')"
                          + tail)
            each = 0.9 * read + 0.1 * ins
            n = rq / each
            print(f"§17.3 a point read with its deadline is {read} bytes on "
                  f"the line, an insert {ins}; 9 reads in 10: 0.9 × {read} + "
                  f"0.1 × {ins} = {each:.1f} bytes a question")
            print(f"§17.3 the kernel's rooms, 10 s in (ch17-queue.txt): "
                  f"{g(rq)} bytes / {each:.1f} = {g(n)} questions, "
                  f"{n / lines:.1f} a phone")
            if cap:
                print(f"§17.3 a question joining then: {g(n)} / {g(cap, 1)} "
                      f"= {n / cap:.1f} s before its turn")

    # §17.4: the overloaded run's goodput, from its own count. The tool
    # counts the answers in time that came in the seconds the phones asked
    # and the one after (its line for each second), over the 20 s.
    if have("ch17-series.txt"):
        none = raw("ch17-series.txt").split(
            "== none, run 1, the tool's count")[1].split("\n== ")[0]
        sec = [(int(n), int(k)) for n, k in re.findall(
            r"^second +(\d+): sent \d+, answered in time (\d+)", none, re.M)]
        every = sum(k for _, k in sec)
        counted = sum(k for n, k in sec if n <= SECONDS + 1)
        print(f"§17.4 (ch17-series.txt) answers in time {g(every)}, "
              f"{g(counted)} of them by second {SECONDS + 1}: {g(counted)} / "
              f"{SECONDS} = {g(counted / SECONDS)} a second; "
              f"{100 * every / 399_988:.1f}% of 399,988 sent")

    # §17.4 and §17.9: goodput, by hand, from the five ways.
    if have("ch17-shed.txt"):
        t = raw("ch17-shed.txt")
        for mode in ("calm", "none", "newest", "oldest", "deadlines",
                     "both"):
            good = all_runs(t, f"{mode}, goodput")
            share = all_runs(t, f"{mode}, answered in time")
            ref = all_runs(t, f"{mode}, refused")
            if not good:
                continue
            sent = (calm if mode == "calm" else over) * SECONDS
            print(f"§17.9 {mode} (ch17-shed.txt): goodput {g(good[0], 1)} "
                  f"a second × {SECONDS} s = {g(good[0] * SECONDS)} answers "
                  f"in time, of about {g(sent)} sent ({share[0]:.1f}%); "
                  f"refused {ref[0]:.1f}%")
        if cap:
            for mode in ("oldest", "both"):
                good = all_runs(t, f"{mode}, goodput")
                if good:
                    print(f"§17.5 {mode}: {g(good[0], 1)} / {g(cap, 1)} = "
                          f"{100 * good[0] / cap:.0f}% of the loop's busy "
                          f"answers")
            print(f"§17.5 half the questions, at most, can be answered: "
                  f"{g(cap, 1)} / {g(over)} = {100 * cap / over:.0f}%")

    # §17.5: a bound on each phone is not a bound on the wait.
    if cap:
        print(f"§17.5 --max-queue 1: up to {g(PHONES)} questions waiting "
              f"across {g(PHONES)} phones; at {g(cap, 1)} a second, "
              f"{g(PHONES)} / {g(cap, 1)} = {PHONES / cap:.2f} s for the last "
              f"to reach the front")

    # §17.10: a million phones in the lab VM.
    if have("ch17-vm-million.txt") and have("ch16-vm-db.txt"):
        full = all_runs(raw("ch16-vm-db.txt"),
                        "busy, from second 30, answered a second")[0]
        for every in (10_000, 5_000):
            rate = 1_000_000 * 1000 // every
            print(f"§17.10 a million phones, one question every "
                  f"{every / 1000:g} s: 1,000,000 / {every / 1000:g} = "
                  f"{g(rate)} a second; {g(rate)} / {g(full, 1)} (chapter "
                  f"16's four full shards) = {rate / full:.2f} times")
        t = raw("ch17-vm-million.txt")
        none = t.split("== every 5000 ms, none:")[1].split("\n== ")[0]
        m = re.search(r"answered \(([\d.]+) a second\).*?average ([\d.]+) ms",
                      none, re.S)
        rate, avg = float(m.group(1)), float(m.group(2)) / 1000
        print(f"§17.10 no rules, every 5 s: in flight = {g(rate, 1)} a "
              f"second × {avg:.3f} s = {g(rate * avg)}")
        m = re.search(r"patience \d+ ms; answered in time (\d+), too late (\d+)",
                      none)
        good = float(re.search(r"goodput ([\d.]+) answers", none).group(1))
        n30 = int(m.group(1))
        print(f"§17.10 no rules: {g(n30)} answers in time / 30.0 s = "
              f"{g(n30 / 30)} a second; the tool's {g(good, 1)} is "
              f"{100 * (n30 / 30 - good) / good:.1f}% less")
        top = max((int(b) for b in re.findall(r"Recv-Q added up (\d+) bytes",
                                                none)))
        lines = [int(w) for w, b in re.findall(
            r"(\d+) with bytes waiting, Recv-Q added up (\d+) bytes", none)
            if int(b) == top][0]
        print(f"§17.10 the kernel's rooms at the most: {g(top)} bytes on "
              f"{g(lines)} lines; / 81.7 bytes a question = "
              f"{g(top / 81.7)} questions")
        pages = max(int(x) for x in re.findall(r"TCP mem (\d+) pages", none))
        print(f"§17.10 TCP's memory at the most: {g(pages)} pages × 4,096 "
              f"bytes = {pages * 4096 / 2**30:.2f} GiB")
        print(f"§17.10 a bound of one question a phone: 1,000,000 phones × 1 "
              f"/ {g(full, 1)} a second = {1_000_000 / full:.1f} s for the "
              f"last to reach the front")
        both = t.split("== every 5000 ms, both:")[1].split("\n== ")[0]
        m = re.search(r"refused (\d+) \(busy (\d+), cancelled past their "
                      r"deadline (\d+)\)", both)
        secs = float(re.search(r"over the ([\d.]+) s the phones asked",
                               both).group(1))
        ans = float(re.search(r"answered \(([\d.]+) a second\)",
                              both).group(1))
        ref = int(m.group(1))
        k = re.search(r"patience \d+ ms; answered in time (\d+), too late (\d+)",
                      both)
        intime, late = int(k.group(1)), int(k.group(2))
        print(f"§17.10 the rules, every 5 s: {g(ref)} refusals / {secs:g} s = "
              f"{g(ref / secs)} a second; answers {g(intime)} in time + "
              f"{g(late)} too late = {g(intime + late)}, / {secs:g} s = "
              f"{g((intime + late) / secs)} a second (the tool's own line, "
              f"over its whole run with the connecting: {g(ans, 1)}); "
              f"{g(ref / secs)} / {g((intime + late) / secs)} = "
              f"{ref / (intime + late):.1f} refusals an answer")
        print(f"§17.10 the door: 500,000 phones / 5 s = 100,000 a second, "
              f"{100 * 100_000 / full:.0f}% of {g(full, 1)}")

    if answers:
        print("-- answers --")
        grows, line, wait = line_after(7, 4, 20)
        print(f"1. the line grows by 7 - 4 = {grows} a minute; after 20 "
              f"minutes {line} people; the next waits {line} / 4 = "
              f"{wait:g} minutes")
        waiting = 10_000 * 2
        print(f"2. at most 10,000 × 2 = {g(waiting)} questions waiting; at "
              f"10,000 a second, {g(waiting)} / 10,000 = "
              f"{waiting / 10_000:g} s")
        if have("ch17-shed.txt"):
            share = all_runs(raw("ch17-shed.txt"),
                             "oldest, answered in time")[0]
            print(f"3. {share:.1f}% of 400,000 = "
                  f"{g(400_000 * share / 100)} answered in time "
                  f"(ch17-shed.txt, the median of the runs)")
        else:
            print("3. (ch17-shed.txt is not there yet)")


if __name__ == "__main__":
    main()
