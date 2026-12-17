#!/usr/bin/env python3
"""Chapter 9, "An HTTP/1.1 server": every number the chapter works out by
hand, worked out again. Python's standard library only (3.9 or newer), so
that a bug in mela's Rust cannot both make a number and confirm it.

    python3 ch09-http/byhand.py             (from the code folder)
    python3 ch09-http/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
MAX_MESSAGE = 1 << 20            # chapter 5: the most a message may be
PHOTO = 30_720                   # Gudiya's photo (its stand-in), bytes
# What curl 8.7.1 sends for `curl http://127.0.0.1:2380/` (ch09-curl.txt).
CURL = (b"GET / HTTP/1.1\r\nHost: 127.0.0.1:2380\r\nUser-Agent: curl/8.7.1\r\n"
        b"Accept: */*\r\n\r\n")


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
    return tuple(float(x) for x in m.groups())


def chunked(pieces):
    """A body in chunks (RFC 9112 7.1): each piece's size in hexadecimal,
    CRLF, the piece, CRLF; then the last chunk, 0, and a blank line."""
    out = b""
    for p in pieces:
        out += f"{len(p):x}".encode() + b"\r\n" + p + b"\r\n"
    return out + b"0\r\n\r\n"


def main():
    answers = "--answers" in sys.argv[1:]

    # The opening: chapter 8's desk reads "GET " as a length.
    first = b"GET "
    n = int.from_bytes(first, "big")
    parts = " + ".join(f"{b} × {256 ** (3 - i):,}" for i, b in enumerate(first))
    print(f"§9 'GET ' is the bytes {list(first)}; as a length: {parts} = {g(n)}")
    print(f"§9 {g(n)} / {g(MAX_MESSAGE)} (chapter 5's largest message) = "
          f"{n / MAX_MESSAGE:,.0f} times too large")

    # §9.1: what curl sends.
    lines = CURL.split(b"\r\n")
    sizes = [len(x) + 2 for x in lines[:-2]] + [2]
    print(f"§9.1 curl's request, line by line with CRLF: "
          f"{' + '.join(str(s) for s in sizes)} = {sum(sizes)} bytes "
          f"(len: {len(CURL)})")

    # §9.2: hexadecimal chunk sizes.
    for h in ("1a", "1b", "7800"):
        digits = " + ".join(f"{int(d, 16)} × {16 ** (len(h) - 1 - i):,}"
                            for i, d in enumerate(h))
        print(f"§9.2 hexadecimal {h} = {digits} = {g(int(h, 16))}")
    body = chunked([b"ghat ", b"boy in blue near the bridge"])
    print(f"§9.2 the test's chunked body: {body!r}, {len(body)} bytes on the "
          f"wire for {5 + 27} bytes of notice")

    # §9.5: the photo's reply, in pieces of 8,192.
    if have("ch09-slow.txt"):
        t = raw("ch09-slow.txt")
        queued = int(re.search(r"reply 200 OK, (\d+) bytes queued; then hang up",
                               t).group(1))
        writes = [int(x) for x in re.findall(r"write -> (\d+) bytes", t)][-4:]
        print(f"§9.5 the photo's reply (ch09-slow.txt): {g(queued)} bytes = "
              f"{queued - PHOTO} of head + {g(PHOTO)} of photo; written "
              f"{' + '.join(g(w) for w in writes)} = {g(sum(writes))}")
        took = re.findall(r"a job back from worker \d+ \(([\d.]+) ms\)", t)[-1]
        print(f"§9.5 the photo's file read in the back room (ch09-slow.txt): "
              f"{took} ms")
        three = int(re.search(r"the three requests: (\d+) bytes", t).group(1))
        heads = [int(x) for x in re.findall(r"head (\d+) bytes", t)]
        print(f"§9.6 three requests in one write: {' + '.join(map(str, heads))} "
              f"= {sum(heads)} bytes (nc sent {three})")

    # §9.6: keep-alive, and a new line for every request.
    if have("ch09-ab.txt"):
        t = raw("ch09-ab.txt")
        k = all_runs(t, "ab -k, requests a second")[0]
        kt = all_runs(t, "ab -k, median time")[0]
        nk = all_runs(t, "ab without -k, requests a second")[0]
        print(f"§9.6 ab -k against ab without (ch09-ab.txt): {g(k)} / {g(nk)} "
              f"= {k / nk:.1f} times as many requests a second")
        print(f"§9.6 chapter 8's rule, 100 requests out at a time, each "
              f"{kt:g} ms (ab's median, in whole ms): 100 / {kt / 1000:g} s = "
              f"{g(100 / (kt / 1000))} a second; measured {g(k)}")

    # §9.7: slowloris.
    drip = 30
    # The first byte goes at once; the other drip - 1 each wait a gap.
    gaps = drip - 1
    print(f"§9.7 a {drip}-byte request, a byte a minute: {gaps} minutes; "
          f"a byte every 5 s: {gaps} × 5 = {gaps * 5} s = {gaps * 5 / 60:.1f} "
          f"minutes; every 9 s: {gaps} × 9 = {gaps * 9} s = {gaps * 9 / 60:.1f} minutes")
    print("§9.7 with the idle timeout alone, the clock restarts at every "
          "byte: 5 s < 10 s, so it never rings")
    print("§9.7 the head's deadline: bytes at 0, 5 and 10 s; the deadline "
          "at 10 s: 2 or 3 bytes, depending on which comes first by a hair")
    if have("ch09-drip.txt"):
        t = raw("ch09-drip.txt")
        m = re.findall(r"hung up on after: median ([\d.]+) s, lowest ([\d.]+) s, "
                       r"highest ([\d.]+) s", t)
        if m:
            med, lo, hi = (float(x) for x in m[-1])
            print(f"§9.7 1,000 slow phones and the deadline (ch09-drip.txt): "
                  f"median {med:.3f} s ({lo:.3f} to {hi:.3f}): "
                  f"{(med - 10) * 1000:.0f} ms after the 10 s")
    per = 2_500_000 / 10_000
    print(f"§9.7 nginx's home page: 10,000 idle lines in about 2.5 million "
          f"bytes: 2,500,000 / 10,000 = {per:.0f} bytes a line")

    # §9.8: the referee.
    if have("ch09-vm-referee.txt"):
        t = raw("ch09-vm-referee.txt")
        for c in (100, 1000):
            m = all_runs(t, f"mela, {c} connections, requests a second")[0]
            x = all_runs(t, f"nginx, {c} connections, requests a second")[0]
            mc = all_runs(t, f"mela, {c} connections, CPU-seconds in 10 s")[0]
            xc = all_runs(t, f"nginx, {c} connections, CPU-seconds in 10 s")[0]
            print(f"§9.8 {g(c)} connections (ch09-vm-referee.txt): mela "
                  f"{g(m)} / nginx {g(x)} = {m / x:.2f}; CPU-seconds in 10 s: "
                  f"mela {mc:g}, nginx {xc:g}; requests per CPU-second: "
                  f"mela {g(m * 10 / mc)}, nginx {g(x * 10 / xc)}")
            bits = x * (PHOTO + 200) * 8 / 1e9
            print(f"§9.8 {g(c)} connections: nginx's {g(x)} photos a second × "
                  f"about {g(PHOTO + 200)} bytes = {bits:.1f} gigabits a second")

    # §9.9: the wall: asking again and again.
    phones = 100_000
    for every in (1, 5, 30):
        print(f"§9.9 {g(phones)} phones asking every {every} s: {g(phones)} / "
              f"{every} = {g(phones / every)} requests a second; a new notice "
              f"waits {every / 2:g} s on average, {every} s at worst")

    if not answers:
        return
    print("-- answers --")
    # 1. A notice in two chunks.
    body = chunked([b"Ghat", b" 3"])
    print(f"Your turn 1: {body!r}: {len(body)} bytes for 6 of notice; with a "
          f"length instead: Content-Length: 6 and the 6 bytes")
    # 2. Asking every 30 s.
    print(f"Your turn 2: {g(phones)} / 30 = {g(phones / 30)} requests a "
          f"second; 15 s late on average, 30 s at worst")
    # 3. Without keep-alive: the rate from the time, by chapter 8's rule.
    if have("ch09-ab.txt"):
        t = raw("ch09-ab.txt")
        nt = all_runs(t, "ab without -k, median time")[0]
        nk = all_runs(t, "ab without -k, requests a second")[0]
        print(f"Your turn 3: 100 / {nt / 1000:g} s = {g(100 / (nt / 1000))} a "
              f"second; measured {g(nk)} (ch09-ab.txt)")


if __name__ == "__main__":
    main()
