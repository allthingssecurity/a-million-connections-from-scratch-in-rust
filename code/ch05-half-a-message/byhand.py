#!/usr/bin/env python3
"""Chapter 5, "Half a message": every number the chapter works out by hand,
worked out again. Python's standard library only (3.9 or newer), so that a
bug in mela's Rust cannot both make a number and confirm it.

    python3 ch05-half-a-message/byhand.py             (from the code folder)
    python3 ch05-half-a-message/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import statistics
import struct
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
GUDIYA = (b"Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits "
          b"at the khoya-paaya tent.\n")
PHOTO = 30720       # Gudiya's photo, bytes (chapter 1)
PREFIX = 4          # the length in front of every message
READ_MAX = 65536    # the most one of mela's reads takes (chapter 5)
CAP = 65536         # the cap in the chapter's runs
SNDBUF = 8192       # the kernel's room for the replies in the slow-motion run
PIECE = 10000       # the phone's pieces in the slow-motion run
EVERY_MS, READ, READ_GAP_MS = 10, 4096, 20   # the slow phone


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


def have(name):
    return os.path.exists(os.path.join(RAW, name))


def photo():
    """mela's stand-in photo: byte i is i mod 256."""
    return bytes(i % 256 for i in range(PHOTO))


def frame(body):
    return struct.pack(">I", len(body)) + body


def spread(vs, d=1):
    return (f"runs {', '.join(g(v, d) for v in vs)}; median "
            f"{g(statistics.median(vs), d)}, from {g(min(vs), d)} to "
            f"{g(max(vs), d)}")


WRITABLE = re.compile(
    r"^(only|always), run \d+: 999 silent: (\d+) wake-ups a second, (\d+) "
    r"lines looked at, CPU ([\d.]+)%; the desk talking: ([\d.]+) wake-ups a "
    r"second, ([\d.]+) lines looked at \(([\d.]+) with nothing to write\), "
    r"CPU ([\d.]+)% \((\d+) seconds\); the desk: median ([\d.]+) ms", re.M)

PHONE = re.compile(
    r"^run \d+: \w+: sent (\d+) photos in (\d+) s, (\d+) bytes back; the "
    r"longest send waited (\d+) ms; hung up on: (\d+);(.*)$", re.M)
SEEN = re.compile(
    r"server first second: queued (\d+) bytes, resident (\d+) KiB; last "
    r"second: queued (\d+) bytes, resident (\d+) KiB; most: queued (\d+) "
    r"bytes, in input buffers (\d+) bytes, resident (\d+) KiB \((\d+) "
    r"seconds\);")
KERNEL = re.compile(
    r"kernel at 5 s: server Send-Q (\S+) Recv-Q (\S+), phone Recv-Q (\S+) "
    r"Send-Q (\S+)")


def phone_runs(name):
    out = []
    for m in PHONE.finditer(raw(name)):
        r = {"sent": int(m.group(1)), "secs": int(m.group(2)),
             "back": int(m.group(3)), "waited": int(m.group(4)),
             "hung": int(m.group(5))}
        s = SEEN.search(m.group(6))
        if s:
            v = [int(x) for x in s.groups()]
            r.update(q1=v[0], rss1=v[1], qn=v[2], rssn=v[3], qmax=v[4],
                     inmax=v[5], rssmax=v[6], seconds=v[7])
        k = KERNEL.search(m.group(6))
        if k:
            r["kernel"] = [int(x) if x.isdigit() else None for x in k.groups()]
        out.append(r)
    return out


def main():
    answers = "--answers" in sys.argv[1:]

    # the opening: chapter 4's server hangs up on the slow phone
    if have("ch05-wall.txt"):
        m = re.search(r"after (\d+) photos sent and (\d+) bytes back", raw("ch05-wall.txt"))
        n, back = int(m.group(1)), int(m.group(2))
        worth = round(back / (PREFIX + PHOTO), 1)
        print(f"§5.0 {g(back)} bytes back / {g(PREFIX + PHOTO)} = {worth} photos' worth; "
              f"{n} − {worth} = {g(n - worth, 1)} went with the line (ch05-wall.txt)")
    print(f"§5.1 the first piece: 4,096 + 4,096 + 1,808 = {g(4096 + 4096 + 1808)}")

    # 5.2: framing
    gl = len(GUDIYA)
    print(f"§5.2 Gudiya's announcement: {gl} bytes; framed: {PREFIX} + {gl} = {PREFIX + gl}; "
          f"its length bytes: {list(frame(GUDIYA)[:4])}")
    p = photo()
    fp = frame(p)
    print(f"§5.2 the photo framed: {PREFIX} + {g(PHOTO)} = {g(len(fp))}; length bytes "
          f"{[hex(b) for b in fp[:4]]}: 0x78 × 256 = {0x78 * 256:,}")
    nl = p.count(b"\n")
    last = p.rindex(b"\n")
    print(f"§5.2 byte 10 in the photo: once in every 256 bytes, {g(PHOTO)} / 256 = {PHOTO // 256} "
          f"(counted: {nl}); the last at byte {g(last)}, so {g(PHOTO)} − {g(last + 1)} = "
          f"{g(PHOTO - last - 1)} bytes wait for a newline that never comes")
    print(f"§5.2 byte 10 once in every 256: in 512 bytes, 512 / 256 = {512 // 256} times")
    print(f"§5.2 the places of a 4-byte length: ones, 256s, 256 × 256 = {256 * 256:,}s, "
          f"256 × 65,536 = {256 * 65536:,}s; tiny: the bytes 0, 0, 1, 4 = 1 × 256 + 4 = "
          f"{struct.unpack('>I', bytes([0, 0, 1, 4]))[0]}")
    print(f"§5.2 the biggest 4-byte length: 2^32 − 1 = {g(2**32 - 1)}; 0x78 = 7 × 16 + 8 = {7 * 16 + 8}")
    gudi = struct.unpack(">I", b"Gudi")[0]
    gb = list(b"Gudi")
    first = gb[0] * 256**3
    print(f"§5.2 \"Gudi\" read as a length: the bytes {gb}; 256 × 256 × 256 = {256**3:,}; "
          f"{gb[0]} × {256**3:,} = {g(first)}, the other three add {g(gudi - first)}: "
          f"{g(gudi)} bytes, about {gudi / 2**30:.2f} GiB (a GiB is {g(2**30)} bytes); "
          f"the most mela takes: 2^20 = {g(2**20)}, {g(2**20)} / {g(PREFIX + PHOTO)} = "
          f"{g(2**20 / (PREFIX + PHOTO), 1)} photos")
    both = PREFIX + gl + len(fp)
    print(f"§5.2 both messages on the wire: {PREFIX + gl} + {g(len(fp))} = {g(both)} bytes")

    # 5.3: the pieces and the input buffer
    a, b, c = 3, 40, 49
    print(f"§5.3 the test's three reads: {a} + {b} + {c} = {a + b + c}; after two, {a} + {b} = {a + b}, "
          f"and {a + b} − {PREFIX} = {a + b - PREFIX} of the 88; after three, {a + b} + {c} = {a + b + c}")
    pieces = [min(PIECE, both - k) for k in range(0, both, PIECE)]
    held, msg1 = [], PREFIX + gl
    total = 0
    for x in pieces:
        total += x
        held.append(total)
    print(f"§5.3 {g(both)} bytes in pieces of {g(PIECE)}: {' + '.join(g(x) for x in pieces)}")
    print(f"§5.3 after the first piece: message 1 whole ({msg1} bytes), "
          f"{g(PIECE)} − {msg1} = {g(PIECE - msg1)} of {g(len(fp))} of the photo; then "
          f"{', '.join(g(h - msg1) for h in held[1:])}")
    if have("ch05-slow.txt"):
        t = raw("ch05-slow.txt")
        here = re.findall(r"message 2 from phone 1: (\d+) of 30724 bytes here", t)
        print(f"§5.3 the server saw the photo grow: {', '.join(g(int(x)) for x in here)} of "
              f"{g(len(fp))} (ch05-slow.txt)")
        got = re.search(r"room for its replies: asked (\d+), got (\d+)", t)
        print(f"§5.4 room for the replies: asked {g(int(got.group(1)))}, got {g(int(got.group(2)))} "
              f"(ch05-slow.txt)")
        writes = [int(x) for x in re.findall(r"write phone 1 -> (\d+) bytes$", t, re.M)]
        notnow = len(re.findall(r"write phone 1 -> not now", t))
        lit = len(re.findall(r"lit for writing: phone 1", t))
        print(f"§5.4 writes: {' + '.join(g(w) for w in writes)} = {g(sum(writes))} "
              f"(= 92 + {g(len(fp))}); \"not now\" {notnow} times; lit for writing {lit} times "
              f"(ch05-slow.txt)")
    print(f"§5.4 the Mac's room for bytes going out: 131,072 = {131072 // 1024} KiB, "
          f"131,072 / {g(len(fp))} = {g(131072 / len(fp), 1)} photos; --sndbuf: 8 × 1,024 = {8 * 1024:,}")
    print(f"§5.4 tiny: 10 bytes through a room of 4: 10 = {10 // 4} × 4 + {10 % 4}; "
          f"after the first write: {g(len(fp))} − {g(SNDBUF)} = {g(len(fp) - SNDBUF)} queued")
    room = SNDBUF
    full_writes, rest = divmod(len(fp), room)
    print(f"§5.4 {g(len(fp))} = {full_writes} × {g(room)} + {g(rest)}: {full_writes + 1} writes, "
          f"{full_writes} of them followed by \"not now\"")

    # 5.5: asking for room to write all the time
    print(f"§5.5 tiny: 3 lamps, 1 ms a round: 1,000 / 1 = 1,000 rounds a second, 3 × 1,000 = {3 * 1000:,} "
          f"looks; a loop busy all second that wakes 4 times: 1,000,000 / 4 = {1000000 // 4:,} µs a wake-up")
    if have("ch05-writable.txt"):
        rs = [m.groups() for m in WRITABLE.finditer(raw("ch05-writable.txt"))]
        for mode in ("only", "always"):
            v = [r for r in rs if r[0] == mode]
            print(f"§5.5 {mode}, 999 silent: wake-ups a second {spread([int(r[1]) for r in v], 0)}; "
                  f"CPU {spread([float(r[3]) for r in v], 2)}% (ch05-writable.txt)")
            print(f"§5.5 {mode}, the desk talking: wake-ups a second "
                  f"{spread([float(r[4]) for r in v], 0)}; CPU {spread([float(r[7]) for r in v], 2)}%; "
                  f"the desk's median {spread([float(r[9]) for r in v], 3)} ms")
        a = [r for r in rs if r[0] == "always"]
        wk = statistics.median(int(r[1]) for r in a)
        lk = statistics.median(int(r[2]) for r in a)
        print(f"§5.5 always: {g(lk)} lines a second / {g(wk)} wake-ups = {g(lk / wk, 1)} a wake-up; "
              f"one wake-up: 1,000,000 µs / {g(wk)} = {g(1e6 / wk, 1)} µs; one line: "
              f"{g(1e9 / lk, 1)} ns")

    # 5.6: Karan's bigger buffer
    print(f"§5.6 the bathtub, tiny: 3 − 1 = {3 - 1} litres a minute; 10 / 2 = {10 // 2} minutes, "
          f"100 / 2 = {100 // 2}")
    inflow = 1000 // EVERY_MS * len(fp)
    outflow = 1000 // READ_GAP_MS * READ
    print(f"§5.6 in: {1000 // EVERY_MS} photos a second × {g(len(fp))} = {g(inflow)} bytes; out at "
          f"most: {1000 // READ_GAP_MS} reads × {g(READ)} = {g(outflow)}; the queue grows by "
          f"{g(inflow)} − {g(outflow)} = {g(inflow - outflow)} bytes a second; in / out = "
          f"{g(inflow / outflow, 1)}")
    if have("ch05-grow.txt"):
        rs = phone_runs("ch05-grow.txt")
        rates = [(r["qn"] - r["q1"]) / (r["seconds"] - 1) for r in rs]
        mem = [(r["rssn"] - r["rss1"]) / (r["seconds"] - 1) for r in rs]
        back = [r["back"] / r["secs"] for r in rs]
        print(f"§5.6 no cap: the queue grew {spread(rates, 0)} bytes a second; resident "
              f"{spread(mem, 0)} KiB a second; came back {spread(back, 0)} bytes a second "
              f"(ch05-grow.txt)")
        print(f"§5.6 no cap: resident at the last second {spread([r['rssn'] for r in rs], 0)} KiB; "
              f"photos sent {spread([r['sent'] for r in rs], 0)} (ch05-grow.txt)")
        k = [r["kernel"] for r in rs if r.get("kernel") and r["kernel"][0] is not None]
        if k:
            print(f"§5.6 no cap, at 5 s the kernel held: server Send-Q {spread([x[0] for x in k], 0)}, "
                  f"phone Recv-Q {spread([x[2] for x in k], 0)} bytes (ch05-grow.txt)")
        last = rs[-1]
        print(f"§5.6 no cap, the last run: queued {g(last['q1'])} after the first second, {g(last['qn'])} after "
              f"the last; resident {g(last['rss1'])} KiB = {g(last['rss1'] / 1024, 1)} MiB, then "
              f"{g(last['rssn'])} KiB = {g(last['rssn'] / 1024, 1)} MiB; the phone read "
              f"{g(last['back'] / last['secs'])} bytes a second, so a reply queued at the end waits "
              f"{g(last['qn'])} / {g(last['back'] / last['secs'])} = "
              f"{g(last['qn'] / (last['back'] / last['secs']), 0)} s (ch05-grow.txt)")
        if k:
            sq = statistics.median(x[0] for x in k)
            pr = statistics.median(x[2] for x in k)
            print(f"§5.6 the kernel's two rooms at 5 s: {g(sq)} + {g(pr)} = {g(sq + pr)} bytes")
        r = statistics.median(rates)
        b = statistics.median(back)
        print(f"§5.6 with the drain as measured: {g(inflow)} − {g(b)} = {g(inflow - b)} bytes a second, "
              f"against the queue's {g(r)}; each second adds {g(r)} / {g(b)} = {g(r / b, 1)} s of the "
              f"phone's reading")
        print(f"§5.6 tiny: 10 phones × 3 MB = {10 * 3} MB a second")
        print(f"§5.6 1,000 such phones: 1,000 × {g(r, 0)} = {g(1000 * r / 1e9, 2)} GB a second; "
              f"48 GiB = 48 × {g(2**30)} = {g(48 * 2**30)} bytes, {g(48 * 2**30 / 1e9, 1)} GB; "
              f"{g(48 * 2**30 / 1e9, 1)} / {g(1000 * r / 1e9, 1)} = "
              f"{g(round(48 * 2**30 / 1e9, 1) / round(1000 * r / 1e9, 1), 0)}; gone in "
              f"{g(48 * 2**30 / (1000 * r), 0)} s")
    # 5.7: the cap
    print(f"§5.7 the cap: 64 × 1,024 = {64 * 1024:,} = 2^16; {g(CAP)} / {g(len(fp))} = "
          f"{g(CAP / len(fp), 1)} photos; tiny backpressure: rooms of 4 photos, 4 + 4 = {4 + 4} more "
          f"photos before the phone waits; tiny cap: a line at 10, replies of 4: 9 + 4 = {9 + 4} = 10 − 1 + 4")
    print(f"§5.7 the kernel's incoming room on the Mac at most: 4,194,304 = {4194304 // 2**20} MiB")
    qmax = CAP - 1 + len(fp)
    inmax = len(fp) - 1 + READ_MAX
    print(f"§5.7 the most a queue holds: just under the cap, then one more reply: "
          f"{g(CAP)} − 1 + {g(len(fp))} = {g(qmax)}; an input buffer: less than one photo, then one "
          f"read: {g(len(fp) - 1)} + {g(READ_MAX)} = {g(inmax)}; together {g(qmax)} + {g(inmax)} = "
          f"{g(qmax + inmax)} bytes a phone, {g((qmax + inmax) / 1e6, 2)} MB")
    print(f"§5.7 10,000 slow phones: 10,000 × {g(qmax + inmax)} = {g(10000 * (qmax + inmax) / 1e9, 2)} GB "
          f"at most")
    for name, label in (("ch05-pause.txt", "pause"), ("ch05-drop.txt", "drop")):
        if not have(name):
            continue
        rs = phone_runs(name)
        print(f"§5.7 {label}: photos sent {spread([r['sent'] for r in rs], 0)}; the longest send "
              f"waited {spread([r['waited'] for r in rs], 0)} ms; hung up on in "
              f"{sum(1 for r in rs if r['hung'])} of {len(rs)} runs ({name})")
        if label == "pause":
            print(f"§5.7 pause: most queued {spread([r['qmax'] for r in rs], 0)} bytes; most in the input "
                  f"buffer {spread([r['inmax'] for r in rs], 0)}; resident "
                  f"{spread([r['rssmax'] for r in rs], 0)} KiB ({name})")
            k = [r["kernel"] for r in rs if r.get("kernel") and r["kernel"][0] is not None]
            tot = [sum(x for x in v if x) for v in k]
            r3 = rs[2]
            print(f"§5.7 the key card, run 3: phone Send-Q {g(r3['kernel'][3])}, server Recv-Q "
                  f"{g(r3['kernel'][1])}, input buffer at most {g(r3['inmax'])}, queue at most "
                  f"{g(r3['qmax'])}, server Send-Q {g(r3['kernel'][0])}, phone Recv-Q {g(r3['kernel'][2])}; "
                  f"the kernel's four: {g(sum(r3['kernel']))} ({name})")
            print(f"§5.7 pause, at 5 s the kernel held (both ends, both ways) {spread(tot, 0)} bytes "
                  f"({name})")
            sent = statistics.median(r["sent"] for r in rs)
            secs = rs[0]["secs"]
            rss = statistics.median(r["rssmax"] for r in rs)
            print(f"§5.7 pause: {g(sent)} photos in {secs} s = {g(sent / secs, 1)} a second, against "
                  f"{1000 // EVERY_MS} the phone wanted to send; resident {g(rss)} KiB = "
                  f"{g(rss / 1024, 1)} MiB")
        else:
            print(f"§5.7 drop: came back before the hang-up {spread([r['back'] for r in rs], 0)} bytes "
                  f"({name})")
            lb = rs[-1]["back"]
            worth = round(lb / len(fp), 1)
            print(f"§5.7 drop, the last run: {g(lb)} / {g(len(fp))} = {worth} photos' worth; "
                  f"{rs[-1]['sent']} − {worth} = {g(rs[-1]['sent'] - worth, 1)} went with the line")

    # 5.8: the lab VM
    if have("ch05-vm-slow.txt"):
        t = raw("ch05-vm-slow.txt")
        got = re.search(r"room for its replies: asked (\d+), got (\d+)", t)
        a, b = int(got.group(1)), int(got.group(2))
        print(f"§5.8 the VM: asked {g(a)}, got {g(b)} = {g(a)} × {b / a:g} = {b // 1024} KiB (ch05-vm-slow.txt)")
        writes = [int(x) for x in re.findall(r"write phone 1 -> (\d+) bytes$", t, re.M)]
        print(f"§5.8 the VM's writes: {' + '.join(g(w) for w in writes)} = {g(sum(writes))} "
              f"(ch05-vm-slow.txt)")
    if have("ch05-vm-trace.txt"):
        t = raw("ch05-vm-trace.txt")
        counts = dict(re.findall(r"^(sendto[^:]*|epoll_ctl\(EPOLL_CTL_MOD\) to \{events=[A-Z|]+\}): (\d+)$", t, re.M))
        for k, v in counts.items():
            print(f"§5.8 the VM under the slow phone, 3 s: {k}: {v} (ch05-vm-trace.txt)")
        part = re.search(r"sendto\(5, .*?, (\d+), MSG_NOSIGNAL, NULL, 0\) = (\d+)$", "\n".join(
            l for l in t.splitlines() if "sendto(" in l and not l.endswith(", 0) = 30724")), re.M)
        if part:
            a, b = int(part.group(1)), int(part.group(2))
            print(f"§5.8 the partial sendto: asked {g(a)}, took {g(b)}; {g(a)} − {g(b)} = {g(a - b)} stay queued")
    if have("ch05-vm-writable.txt"):
        rs = [m.groups() for m in WRITABLE.finditer(raw("ch05-vm-writable.txt"))]
        for mode in ("only", "always"):
            v = [r for r in rs if r[0] == mode]
            print(f"§5.8 the VM, {mode}, 999 silent: wake-ups a second "
                  f"{spread([int(r[1]) for r in v], 0)}; CPU {spread([float(r[3]) for r in v], 2)}% "
                  f"(ch05-vm-writable.txt)")
    for name in ("ch05-vm-grow.txt", "ch05-vm-pause.txt"):
        if have(name):
            rs = phone_runs(name)
            if rs and "qn" in rs[0]:
                print(f"§5.8 the VM, {name[len('ch05-vm-'):-4]}: last second queued {spread([r['qn'] for r in rs], 0)} "
                      f"bytes, resident {spread([r['rssn'] for r in rs], 0)} KiB; photos sent "
                      f"{spread([r['sent'] for r in rs], 0)} ({name})")

    if answers:
        your_turn()


def your_turn():
    print("-- answers --")
    body, piece = 1000, 300
    wire = PREFIX + body
    seen, out = 0, []
    while seen < wire:
        seen = min(seen + piece, wire)
        out.append(seen)
    print(f"1. {PREFIX} + {g(body)} = {g(wire)} bytes in reads of {piece}: the buffer holds "
          f"{', '.join(g(x) for x in out)}; {len(out)} reads; the length is known after the first; "
          f"the message is whole after read {len(out)}")
    reply = PREFIX + 100000
    n, rest = divmod(reply, SNDBUF)
    print(f"2. {g(reply)} = {n} × {g(SNDBUF)} + {g(rest)}: {n + 1} writes, {n} \"not now\", "
          f"{n} wake-ups lit for writing (if the phone reads as fast as it comes)")
    qmax = CAP - 1 + PREFIX + PHOTO
    inmax = PREFIX + PHOTO - 1 + READ_MAX
    rate = 1000 // EVERY_MS * (PREFIX + PHOTO) - 1000 // READ_GAP_MS * READ
    print(f"3. 2,000 slow phones with the cap: 2,000 × {g(qmax + inmax)} = "
          f"{g(2000 * (qmax + inmax) / 1e6, 0)} MB at most; without it, for 60 s: 2,000 × 60 × "
          f"{g(rate)} = {g(2000 * 60 * rate / 1e9, 0)} GB")


if __name__ == "__main__":
    main()
