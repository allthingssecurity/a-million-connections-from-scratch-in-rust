#!/usr/bin/env python3
"""Chapter 10, "A message broker": every number the chapter works out by
hand, worked out again. Python's standard library only (3.9 or newer), so
that a bug in mela's Rust cannot both make a number and confirm it.

    python3 ch10-broker/byhand.py             (from the code folder)
    python3 ch10-broker/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
PHOTO = 30_720                   # Gudiya's photo (its stand-in), bytes
GUDIYA = (b"Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits "
          b"at the khoya-paaya tent.\n")
CHANNEL = b"khoya-paaya"
MIB = 1024 * 1024                # redis.conf's "1mb"
MAC_PHONES = 10_000
VM_PHONES = 100_000


def g(n, d=0):
    """A number with commas, as the chapter prints it."""
    return f"{n:,.{d}f}"


def raw(name):
    with open(os.path.join(RAW, name)) as f:
        return f.read()


def have(name):
    return os.path.exists(os.path.join(RAW, name))


# RESP2, written out again from the protocol's page, not from mela.
def bulk(b):
    return b"$" + str(len(b)).encode() + b"\r\n" + b + b"\r\n"


def array(items):
    return b"*" + str(len(items)).encode() + b"\r\n" + b"".join(items)


def command(*args):
    return array([bulk(a) for a in args])


def parts(wire_items):
    """The sizes of an array's pieces: its header, then each bulk string."""
    return " + ".join(str(len(x)) for x in wire_items)


def section(text, name):
    """The part of a fan-out file between '== name' and the next '=='."""
    m = re.search(r"^== " + name + r"\n(.*?)(?=^== |\Z)", text, re.S | re.M)
    return m.group(1) if m else ""


def fan(text, who):
    """One server's fan-out: the last phone's times, the PONG wait, the
    broker's own timings (mela) and the peak memory."""
    s = section(text, who)
    lasts = [float(x) for x in re.findall(r"the last after ([\d.]+) ms", s)]
    medians = [float(x) for x in
               re.findall(r"the median phone after ([\d.]+) ms", s)]
    firsts = [float(x) for x in re.findall(r"the first after ([\d.]+) ms", s)]
    pong = re.search(r"(\d+) PONGs, each back after median ([\d.]+) ms, the "
                     r"longest ([\d.]+) ms", s)
    queued = [float(x) for x in re.findall(r"queued in ([\d.]+) ms", s)]
    written = [float(x) for x in re.findall(r"written in ([\d.]+) ms", s)]
    full = [int(x) for x in re.findall(r"(\d+) KiB with every queue full", s)]
    before = [int(x) for x in re.findall(r"resident (\d+) KiB before", s)]
    peak = re.search(r"the most the server held: (\d+) KiB", s)
    per_call = re.search(r"usec_per_call=([\d.]+)", s)
    used_peak = re.search(r"used_memory_peak:(\d+)", s)
    threads = re.search(r"threads in the server: (\d+)", s)
    return {
        "lasts": lasts, "medians": medians, "firsts": firsts,
        "pong": (int(pong.group(1)), float(pong.group(2)),
                 float(pong.group(3))) if pong else None,
        "queued": queued, "written": written, "full": full,
        "before": before,
        "peak": int(peak.group(1)) if peak else None,
        "per_call": float(per_call.group(1)) if per_call else None,
        "used_peak": int(used_peak.group(1)) if used_peak else None,
        "threads": int(threads.group(1)) if threads else None,
    }


def median(v):
    s = sorted(v)
    n = len(s)
    return (s[(n - 1) // 2] + s[n // 2]) / 2


def fanout_lines(label, name, phones):
    t = raw(name)
    m, c, r = fan(t, "mela"), fan(t, "copy"), fan(t, "redis")
    for who, f in (("mela", m), ("mela --copy", c), ("Redis", r)):
        if not f["lasts"]:
            continue
        print(f"{label} {who}, {g(phones)} phones ({name}): the last phone "
              f"after median {median(f['lasts']):.1f} ms "
              f"({min(f['lasts']):.1f} to {max(f['lasts']):.1f}); the median "
              f"phone {median(f['medians']):.1f} ms; the first "
              f"{median(f['firsts']):.2f} ms")
        if f["pong"]:
            print(f"{label} {who}: a PING meanwhile: median "
                  f"{f['pong'][1]:.3f} ms, the longest {f['pong'][2]:.1f} ms")
        if f["peak"]:
            print(f"{label} {who}: the most the server held: {g(f['peak'])} "
                  f"KiB = {f['peak'] / 1024:,.1f} MiB = "
                  f"{f['peak'] * 1024 / phones:,.0f} bytes a phone")
    for who, f in (("mela", m), ("mela --copy", c)):
        if f["written"]:
            w, q = median(f["written"]), median(f["queued"])
            print(f"{label} {who}: one PUBLISH: queued in median {q:.3f} ms, "
                  f"{q * 1_000_000 / phones:,.0f} ns a phone; "
                  f"written in median {w:.1f} ms; {w * 1000 / phones:.2f} µs "
                  f"a phone; the queues held {g(median(f['full']))} KiB, "
                  f"{g(median(f['full']) - median(f['before']))} more than "
                  f"before")
    if r["per_call"]:
        print(f"{label} Redis: PUBLISH, inside the command (INFO "
              f"commandstats): {r['per_call'] / 1000:.1f} ms a call = "
              f"{r['per_call'] / phones:.2f} µs a phone")
    if r["used_peak"]:
        print(f"{label} Redis: used_memory_peak {g(r['used_peak'])} bytes = "
              f"{r['used_peak'] / MIB:,.1f} MiB")
    if m["peak"] and c["peak"] and r["peak"]:
        print(f"{label} the copies: mela --copy held {g(c['peak'] - m['peak'])}"
              f" KiB more than mela; {phones:,} × {g(PUSH)} bytes = "
              f"{g(phones * PUSH / 1024)} KiB")
    return m, c, r


PUSH = len(array([bulk(b"message"), bulk(CHANNEL), bulk(b"x" * PHOTO)]))


def main():
    answers = "--answers" in sys.argv[1:]

    # §10 (the opening): chapter 9's wall, asking again and again.
    phones = VM_PHONES
    print(f"§10 {g(phones)} phones asking every 5 s: {g(phones)} / 5 = "
          f"{g(phones / 5)} requests a second; a new notice waits 2.5 s on "
          f"average, 5 s at worst")
    print(f"§10.1 the desk tells instead: 1 PUBLISH, then {g(phones)} "
          f"messages, once; a phone that subscribed asks nothing more")
    print("§10.1 three phones on khoya-paaya, one PUBLISH: the broker sends "
          "3 messages; the reply to the desk says 3")

    # §10.2: RESP.
    sub = [b"*2\r\n", bulk(b"SUBSCRIBE"), bulk(CHANNEL)]
    print(f"§10.2 redis-cli's SUBSCRIBE khoya-paaya: {parts(sub)} = "
          f"{len(b''.join(sub))} bytes")
    ok = [b"*3\r\n", bulk(b"subscribe"), bulk(CHANNEL), b":1\r\n"]
    print(f"§10.2 the answer, subscribe khoya-paaya 1: {parts(ok)} = "
          f"{len(b''.join(ok))} bytes")
    text = [b"$88\r\n", GUDIYA, b"\r\n"]
    pub = [b"*3\r\n", bulk(b"PUBLISH"), bulk(CHANNEL)] + text
    print(f"§10.2 PUBLISH khoya-paaya with Gudiya's {len(GUDIYA)}-byte text: "
          f"{parts(pub)} = {len(b''.join(pub))} bytes")
    msg = [b"*3\r\n", bulk(b"message"), bulk(CHANNEL)] + text
    print(f"§10.2 the message each subscriber gets: {parts(msg)} = "
          f"{len(b''.join(msg))} bytes")
    photo = [b"*3\r\n", bulk(b"message"), bulk(CHANNEL),
             b"$30720\r\n", b"x" * PHOTO, b"\r\n"]
    print(f"§10.2 the same with the photo: {parts(photo)} = "
          f"{len(b''.join(photo))} bytes; the photo is "
          f"{PHOTO / len(b''.join(photo)) * 100:.2f}% of it")
    print(f"§10.2 +PONG\\r\\n: 1 + 4 + 2 = {len(b'+PONG' + chr(13).encode() + chr(10).encode())} bytes; "
          f":1\\r\\n: 1 + 1 + 2 = 4 bytes")
    print("§10.2 PING while subscribed: *2\\r\\n $4\\r\\npong\\r\\n "
          f"$0\\r\\n\\r\\n: 4 + 10 + 6 = "
          f"{len(array([bulk(b'pong'), bulk(b'')]))} bytes")

    # §10.3: a photo in pieces.
    print(f"§10.3 after $30720\\r\\n the parser waits for 30,720 + 2 = "
          f"{PHOTO + 2} bytes, counting, not searching")
    reads = [8192, 8192, 8192, PUSH - 3 * 8192]
    print(f"§10.3 the photo's PUBLISH ({PUSH} bytes) in reads of at most "
          f"8,192: {' + '.join(g(r) for r in reads)} = {g(sum(reads))}")
    print(f"§10.3 a bad length: $9999999 is {9_999_999 / MIB:.1f} MiB, more "
          f"than 1 MiB (1,048,576): refused")

    # §10.4: redis-cli and the bytes.
    if have("ch10-bytes.txt"):
        t = raw("ch10-bytes.txt")
        sizes = [int(x) for x in re.findall(r"(?:sends|gets) (\d+) bytes", t)]
        print(f"§10.4 the session by hand (ch10-bytes.txt): "
              f"{len(sizes)} pieces, {g(sum(sizes))} bytes in all, the same "
              f"from Redis's server: "
              f"{'yes' if 'every byte the same' in t else 'no'}")
    print("§10.4 UNSUBSCRIBE's answer: *3\\r\\n $11\\r\\nunsubscribe\\r\\n "
          f"$11\\r\\nkhoya-paaya\\r\\n :0\\r\\n: 4 + 18 + 18 + 4 = "
          f"{len(array([bulk(b'unsubscribe'), bulk(CHANNEL), b':0' + bytes([13, 10])]))} bytes")

    # §10.5: the fan-out.
    print(f"§10.5 one photo to {g(MAC_PHONES)} phones: {g(MAC_PHONES)} × "
          f"{g(PUSH)} = {g(MAC_PHONES * PUSH)} bytes, about "
          f"{MAC_PHONES * PUSH / 1e6:.0f} million")
    print(f"§10.5 one photo to {g(VM_PHONES)} phones: {g(VM_PHONES)} × "
          f"{g(PUSH)} = {g(VM_PHONES * PUSH)} bytes, about "
          f"{VM_PHONES * PUSH / 1e9:.2f} billion = "
          f"{VM_PHONES * PUSH / 1024 ** 3:.2f} GiB")
    entry = 24
    print(f"§10.5 shared: one {g(PUSH)}-byte message, and in each queue a "
          f"pointer and a length ({entry} bytes with its tag): "
          f"{g(VM_PHONES)} × {entry} = {g(VM_PHONES * entry)} bytes = "
          f"{VM_PHONES * entry / MIB:.1f} MiB")
    print(f"§10.5 copied: {g(PUSH)} / {entry} = about "
          f"{PUSH / entry:,.0f} times as much per phone")
    if have("ch10-fanout.txt"):
        fanout_lines("§10.5 the Mac:", "ch10-fanout.txt", MAC_PHONES)
    if have("ch10-vm-fanout.txt"):
        m, c, r = fanout_lines("§10.5 the VM:", "ch10-vm-fanout.txt",
                               VM_PHONES)
        if m["lasts"] and r["lasts"]:
            print(f"§10.6 the VM: Redis's last phone / mela's: "
                  f"{median(r['lasts']):.1f} / {median(m['lasts']):.1f} = "
                  f"{median(r['lasts']) / median(m['lasts']):.2f}")
        if m["written"] and m["pong"]:
            print(f"§10.6 the VM: the longest PONG {m['pong'][2]:.1f} ms, "
                  f"against one publish's writing, {median(m['written']):.1f}"
                  f" ms")

    # §10.6: strace and redis-benchmark.
    if have("ch10-vm-strace.txt"):
        t = raw("ch10-vm-strace.txt")
        for who in ("mela", "redis"):
            s = section(t, who)
            n = re.search(r"threads in the server: (\d+)", s)
            tcp = re.search(r"threads that wrote to a TCP line: (\d+)", s)
            if n and tcp:
                print(f"§10.6 strace, {who} (ch10-vm-strace.txt): "
                      f"{n.group(1)} threads, {tcp.group(1)} of them wrote "
                      f"to the phones' lines")
    if have("ch10-vm-bench.txt"):
        t = raw("ch10-vm-bench.txt")
        for who in ("mela", "redis"):
            for what in ("PING", "PUBLISH"):
                m = re.search(who + ", " + what + r", requests a second, all "
                              r"runs: the median of the runs ([\d.]+)", t)
                if m:
                    print(f"§10.6 redis-benchmark, {who}, {what} "
                          f"(ch10-vm-bench.txt): {g(float(m.group(1)))} a "
                          f"second")

    # §10.7: the phone that never reads.
    hard, soft = 32 * MIB, 8 * MIB
    print(f"§10.7 32mb = 32 × 1,024 × 1,024 = {g(hard)} bytes; 8mb = "
          f"{g(soft)} bytes")
    print(f"§10.7 photos to fill them: {g(hard)} / {g(PUSH)} = "
          f"{hard / PUSH:,.1f}; {g(soft)} / {g(PUSH)} = {soft / PUSH:,.1f}")
    print(f"§10.7 330 photos: 330 × {g(PUSH)} = {g(330 * PUSH)} bytes, "
          f"over 8 MiB and under 32 MiB")
    print(f"§10.7 the VM, 450 photos: 450 × {g(PUSH)} = {g(450 * PUSH)} "
          f"bytes; less the 2.6 MB its kernel keeps, still over 8 MiB")
    if have("ch10-vm-slow.txt"):
        s = section(raw("ch10-vm-slow.txt"), "mela, mela slow --photos 450")
        p = re.search(r"(\d+) photos and (\d+) texts", s)
        q = re.search(r"(\d+) bytes queued, over the soft limit", s)
        h = section(raw("ch10-vm-slow.txt"), "mela, mela slow --photos 2000")
        k = re.search(r"the slow phone found (\d+) bytes", h)
        if p and q and k:
            sent = int(p.group(1)) * PUSH + int(p.group(2)) * 130
            print(f"§10.7 the VM, mela, --photos 450 (ch10-vm-slow.txt): "
                  f"{p.group(1)} photos + {p.group(2)} texts = {g(sent)} "
                  f"bytes; queued at the cut {g(int(q.group(1)))}; "
                  f"{g(sent)} - {g(int(q.group(1)))} = "
                  f"{g(sent - int(q.group(1)))}, what the kernel kept in the "
                  f"hard run: {g(int(k.group(1)))}")
    for name, where in (("ch10-slow.txt", "the Mac"),
                        ("ch10-vm-slow.txt", "the VM")):
        if not have(name):
            continue
        t = raw(name)
        for who in ("mela", "redis"):
            for photos in (2000, 330):
                s = section(t, f"{who}, mela slow --photos {photos}")
                p = re.search(r"(\d+) photos and (\d+) texts", s)
                kept = re.search(r"the slow phone found (\d+) bytes", s)
                cut = re.search(r"the reply said 0 after ([\d.]+) s: the slow "
                                r"phone was cut off, ([\d.]+) s after", s)
                if not (p and kept and "its line had ended" in s):
                    continue
                n, texts, k = int(p.group(1)), int(p.group(2)), int(kept.group(1))
                sent = n * PUSH + texts * len(b"".join(msg))
                queued = sent - k
                line = (f"§10.7 {where}, {who}, --photos {photos} ({name}): "
                        f"{n} photos + {texts} texts = {g(sent)} bytes; the "
                        f"kernel kept {g(k)}; so {g(queued)} waited in the "
                        f"queue")
                qm = re.search(r"(\d+) bytes queued, (?:at or )?over the", s)
                om = re.search(r"omem=(\d+)", s)
                if qm:
                    line += f" (mela's log: {g(int(qm.group(1)))})"
                if om:
                    line += f" (Redis's omem: {g(int(om.group(1)))})"
                if cut:
                    line += (f"; cut off {cut.group(2)} s after the last "
                             f"photo")
                print(line)

    # §10.8: the wall.
    print("§10.8 a phone that subscribes at 9:00 to a notice published at "
          "7:10 receives 0 messages: PUBLISH said :0 for nobody listening")

    if not answers:
        return
    print("-- answers --")
    # 1. A second channel's message.
    ch = b"ghat-3"
    text = b"Boy, 8 years, blue shirt"
    w = [b"*3\r\n", bulk(b"message"), bulk(ch), bulk(text)]
    print(f"1. the message on ghat-3: {parts(w)} = {len(b''.join(w))} bytes; "
          f"the PUBLISH that sends it: "
          f"{len(command(b'PUBLISH', ch, text))} bytes")
    # 2. The fan-out's bytes for 1,000,000 phones.
    print(f"2. 1,000,000 phones × {g(PUSH)} = {g(1_000_000 * PUSH)} bytes, "
          f"about {1_000_000 * PUSH / 1e9:.1f} billion; copies: "
          f"{1_000_000 * PUSH / 1024 ** 3:.1f} GiB; shared: "
          f"{g(PUSH)} + 1,000,000 × 24 = {g(PUSH + 24_000_000)} bytes")
    # 3. The soft limit at Gudiya's text size.
    txt = len(b"".join(msg))
    print(f"3. 8 MiB / {txt} bytes = {soft / txt:,.0f} texts to reach the "
          f"soft limit; 32 MiB / {txt} = {hard / txt:,.0f} for the hard one")


if __name__ == "__main__":
    main()
