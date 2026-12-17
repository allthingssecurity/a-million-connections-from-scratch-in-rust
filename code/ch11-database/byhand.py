#!/usr/bin/env python3
"""Chapter 11, "A tiny database server, the ScyllaDB way": every number the
chapter works out by hand, worked out again. Python's standard library only
(3.9 or newer), so that a bug in mela's Rust cannot both make a number and
confirm it.

    python3 ch11-database/byhand.py             (from the code folder)
    python3 ch11-database/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file;
it is left out when that file is not there yet.
"""
import os
import re
import struct
import sys
import zlib

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
# Gudiya's notice, as every INSERT of Chetan's carries it (87 bytes).
NOTICE = ("Gudiya, 5 years, red frock, lost near ghat 3. "
          "Her mother waits at the khoya-paaya tent.")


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


def startup(params):
    """A startup message (protocol 3.0): length, version, name=value pairs
    each ending in a zero byte, and one more zero byte."""
    body = struct.pack("!i", 3 << 16)
    for k, v in params:
        body += k.encode() + b"\0" + v.encode() + b"\0"
    body += b"\0"
    return struct.pack("!i", 4 + len(body)) + body


def message(kind, body):
    """A message after the startup: one byte of kind, four of length (which
    counts itself but not the kind), the body."""
    return kind + struct.pack("!i", 4 + len(body)) + body


def log_entry(ident, text):
    """mela's commit log entry: length, CRC-32 of the rest, kind (1 put),
    the id, the text."""
    rest = b"\x01" + struct.pack("<q", ident) + text.encode()
    return struct.pack("<II", len(rest), zlib.crc32(rest)) + rest


def main():
    answers = "--answers" in sys.argv[1:]

    # §11.1: the SSLRequest and the startup message.
    code = 80877103
    print(f"§11.1 SSLRequest: 4 bytes of length (8) + 4 of code: {g(code)} = "
          f"{code >> 16} × 65,536 + {code & 0xffff} (0x{code:08x})")
    psql = startup([("user", "khoya"), ("database", "desk"),
                    ("application_name", "psql")])
    print(f"§11.1 psql's startup message: 4 + 4 + {len('user khoya ')} + "
          f"{len('database desk ')} + {len('application_name psql ')} + 1 = "
          f"{len(psql)} bytes; version 3.0 = 3 × 65,536 = {3 << 16}")
    msgs = [message(b"R", struct.pack("!i", 0))]
    for k, v in [("server_version", "19.0 (mela)"),
                 ("server_encoding", "UTF8"), ("client_encoding", "UTF8"),
                 ("DateStyle", "ISO, MDY"), ("integer_datetimes", "on"),
                 ("standard_conforming_strings", "on")]:
        msgs.append(message(b"S", k.encode() + b"\0" + v.encode() + b"\0"))
    msgs.append(message(b"K", struct.pack("!ii", 1, 2654435761 % 2**32 - 2**32)))
    msgs.append(message(b"Z", b"I"))
    sizes = [len(m) for m in msgs]
    print(f"§11.1 mela's answer: {' + '.join(map(str, sizes))} = "
          f"{sum(sizes)} bytes in one write")
    q = "SELECT * FROM notices WHERE id = 1"
    print(f"§11.1 the query '{q}': 1 + 4 + {len(q)} + 1 = "
          f"{len(message(b'Q', q.encode() + bytes(1)))} bytes")
    print(f"§11.1 CommandComplete 'INSERT 0 1': 1 + 4 + 10 + 1 = "
          f"{len(message(b'C', b'INSERT 0 1' + bytes(1)))} bytes; "
          f"ReadyForQuery: 1 + 4 + 1 = {len(message(b'Z', b'I'))}")

    # §11.3: the commit log entry.
    e = log_entry(1, NOTICE)
    print(f"§11.3 Gudiya's notice in the commit log: 4 + 4 + 1 + 8 + "
          f"{len(NOTICE)} = {len(e)} bytes (CRC-32 {zlib.crc32(e[8:]):08x})")

    # §11.3: one sync for each write, or one for many.
    sync_ms = 4.0
    print(f"§11.3 one write a sync, {sync_ms:g} ms a sync: 1,000 / "
          f"{sync_ms:g} = {g(1000 / sync_ms)} writes a second at most")
    if have("ch11-commit.txt"):
        t = raw("ch11-commit.txt")
        each = all_runs(t, "each, sync full, inserts a second")
        group = all_runs(t, "group, sync full, inserts a second")
        per = all_runs(t, "group, sync full, writes a sync")
        if each and group and per:
            e, gr, p = each[0], group[0], per[0]
            print(f"§11.3 (ch11-commit.txt) each: 1,000 / {g(e, 1)} = "
                  f"{1000 / e:.2f} ms a fsync; 100 phones / {g(e, 1)} = "
                  f"{g(100 / e * 1000)} ms (chapter 8's rule)")
            print(f"§11.3 group: {g(gr, 1)} / {g(e, 1)} = {gr / e:.0f} times "
                  f"as many; {g(gr, 1)} / {p:g} = {g(gr / p)} fsyncs a "
                  f"second, 1,000 / {g(gr / p)} = {1000 / round(gr / p):.2f} "
                  f"ms each; 2 × {1000 / round(gr / p):.2f} = "
                  f"{2 * 1000 / round(gr / p):.1f} ms")
        plain = all_runs(t, "each, sync plain, inserts a second")
        if plain and each:
            print(f"§11.3 plain fsync, one write a sync: 1,000,000 / "
                  f"{g(plain[0], 1)} = {1e6 / plain[0]:.0f} µs; F_FULLFSYNC "
                  f"{g(1e6 / each[0])} µs, {plain[0] / each[0]:.0f} times as "
                  f"long")

    # §11.5: the SSTable's sizes.
    rows, every = 13, 16
    row = 13 + 87
    print(f"§11.5 one row in an SSTable: 13 + 87 = {row} bytes; the index: "
          f"one entry of 16 bytes every {every} rows; footer 48 bytes")
    print(f"§11.5 1,000,000 rows: index entries 1,000,000 / {every} = "
          f"{g(1_000_000 / every)}, × 16 = {g(1_000_000 / every * 16)} bytes "
          f"in memory; one read: at most {every} rows × {row} = "
          f"{g(every * row)} bytes")
    print(f"§11.5 a memtable of 4,096 KiB of log holds about 4,194,304 / 104 "
          f"= {g(4096 * 1024 / 104)} notices of Gudiya's size")

    # §11.8: what periodic mode can lose.
    for rate in (1_000, 10_000):
        print(f"§11.8 periodic, synced every 10 s, {g(rate)} writes a second:"
              f" at worst {g(rate)} × 10 = {g(rate * 10)} acknowledged writes "
              f"lost, {g(rate * 5)} on average")
    if have("ch11-crash.txt"):
        t = raw("ch11-crash.txt")
        cut = re.findall(r"segment \d+: (\d+) bytes written, (\d+) synced: "
                         r"(\d+) bytes cut", t)
        for w, sy, c in cut:
            w, sy, c = int(w), int(sy), int(c)
            print(f"§11.8 (ch11-crash.txt) a cut: {g(w)} - {g(sy)} = {g(c)} "
                  f"bytes, / 104 = {c / 104:.0f} entries")
        lost = [int(x) for x in re.findall(r"lost: (\d+);", t) if x != "0"]
        for n in lost:
            print(f"§11.8 lost {g(n)} at 10,000 a second: {g(n)} / 10,000 = "
                  f"{n / 10000:.1f} s of inserts")

    # §11.9: the ladder.
    for phones in (100, 1_000, 10_000, 100_000):
        print(f"§11.9 {g(phones)} phones, one query a second each: "
              f"{g(phones)} queries a second offered")
    print("§11.9 100 phones: 50 INSERTs a second, one every 1,000 / 50 = "
          "20 ms, against a fsync of about 4 ms: 1 a fsync")
    print(f"§11.9 10,000 phones: 5,000 INSERTs a second × 0.004 s = "
          f"{5000 * 0.004:g} writes waiting for each fsync")
    if have("ch11-ladder.txt"):
        t = raw("ch11-ladder.txt")
        k = all_runs(t, "10000 phones, memory a phone")
        q = all_runs(t, "10000 phones, queries a second")
        c = all_runs(t, "10000 phones, the loop's CPU")
        if k and q and c:
            print(f"§11.9 (ch11-ladder.txt) 0.42 × 10,000 = "
                  f"{g(k[0] * 10_000)} KiB, {k[0] * 10_000 / 1024:.1f} MiB; "
                  f"the loop: {c[0] / 100:g} s a second / {g(q[0], 1)} = "
                  f"{c[0] / 100 / q[0] * 1e6:.1f} µs a query")
    if have("ch11-busy.txt"):
        t = raw("ch11-busy.txt")
        b = all_runs(t, "1000 busy phones, queries a second")
        c = all_runs(t, "1000 busy phones, the loop's CPU")
        if b and c:
            print(f"§11.9 (ch11-busy.txt) the loop's {c[0] / 100:g} s of the "
                  f"core a second / {g(b[0], 1)} queries"
                  f" = {c[0] / 100 * 1e6 / b[0]:.1f} µs of the loop a query; "
                  f"1,000 busy phones / {g(b[0])} a second = "
                  f"{1000 / b[0] * 1000:.1f} ms each (chapter 8's rule)")

    if have("ch11-busy.txt"):
        t = raw("ch11-busy.txt")
        b = all_runs(t, "10000 busy phones, queries a second")
        if b:
            print(f"§11.9 (ch11-busy.txt) 10,000 busy phones / {g(b[0], 1)} a "
                  f"second = {10000 / b[0] * 1000:.0f} ms each")
    if have("ch11-pgbench.txt") and have("ch11-commit.txt"):
        m = re.search(r"tps = ([\d.]+)", raw("ch11-pgbench.txt"))
        gr = all_runs(raw("ch11-commit.txt"), "group, sync full, inserts a second")
        if m and gr:
            tps = float(m.group(1))
            print(f"§11.9 (ch11-pgbench.txt) pgbench {g(tps, 1)} against "
                  f"{g(gr[0], 1)}: {(tps / gr[0] - 1) * 100:.0f}% apart")
    if have("ch11-vm-commit.txt"):
        e = all_runs(raw("ch11-vm-commit.txt"), "each, sync full, inserts a second")
        if e:
            print(f"§11.3 (ch11-vm-commit.txt) the VM: 1,000 / {g(e[0], 1)} = "
                  f"{1000 / e[0]:.2f} ms a fsync")
    if have("ch11-vm-ladder.txt"):
        t = raw("ch11-vm-ladder.txt")
        k = all_runs(t, "100000 phones, memory a phone")
        q = all_runs(t, "100000 phones, queries a second")
        c = all_runs(t, "100000 phones, the loop's CPU")
        if k and q and c:
            print(f"§11.9 (ch11-vm-ladder.txt) {k[0]:g} × 100,000 = "
                  f"{g(k[0] * 100_000)} KiB, {k[0] * 100_000 / 1024:.0f} MiB; "
                  f"the loop: {c[0] / 100:g} / {g(q[0], 1)} = "
                  f"{c[0] / 100 / q[0] * 1e6:.1f} µs a query")
    if have("ch11-vm-busy.txt"):
        t = raw("ch11-vm-busy.txt")
        b = all_runs(t, "1000 busy phones, queries a second")
        c = all_runs(t, "1000 busy phones, the loop's CPU")
        h = all_runs(t, "100000 busy phones, queries a second")
        if b and c and h:
            print(f"§11.9 (ch11-vm-busy.txt) the loop's {c[0] / 100:g} s of "
                  f"the core a second / {g(b[0], 1)} = "
                  f"{c[0] / 100 * 1e6 / b[0]:.1f} µs a query; 100,000 busy phones / "
                  f"{g(h[0], 1)} a second = {100000 / h[0]:.2f} s each")

    # §11.10: PostgreSQL's memory.
    for name in ("ch11-pg.txt", "ch11-vm-pg.txt"):
        if have(name):
            t = raw(name)
            for phones in (1000, 10000):
                k = all_runs(t, f"postgres, {phones} phones, memory a "
                             f"connection (each page once)")
                if k:
                    print(f"§11.10 ({name}) {g(phones)} connections × "
                          f"{g(k[0])} KiB = {g(phones * k[0])} KiB, "
                          f"{phones * k[0] / 1048576:.1f} GiB")

    if have("ch11-pg.txt") and have("ch11-ladder.txt"):
        pg = all_runs(raw("ch11-pg.txt"), "postgres, 1000 phones, memory a "
                      "connection (each page once)")
        me = all_runs(raw("ch11-ladder.txt"), "1000 phones, memory a phone")
        if pg and me:
            print(f"§11.10 1,000 phones: {g(pg[0])} KiB / {me[0]:g} KiB = "
                  f"{g(pg[0] / me[0])} times as much")

    if have("ch11-vm-pg.txt"):
        t = raw("ch11-vm-pg.txt")
        k = all_runs(t, "postgres, 1000 phones, memory a connection (each page once)")
        m = re.findall(r"^(\d+) s: (\d+) processes; (\d+) MiB available", t, re.M)
        if k and m:
            print(f"§11.10 (ch11-vm-pg.txt) 10,000 × {g(k[0])} KiB = "
                  f"{g(10000 * k[0])} KiB, {10000 * k[0] / 1048576:.0f} GiB")
            top = max(m, key=lambda r: int(r[1]))
            free0, freet, n = int(m[0][2]), int(top[2]), int(top[1])
            print(f"§11.10 {g(free0)} - {g(freet)} = {g(free0 - freet)} MiB "
                  f"with {g(n)} processes: {(free0 - freet) / n:.1f} MiB each")

    if not answers:
        return
    print("-- answers --")
    s = startup([("user", "chetan"), ("database", "desk"),
                 ("application_name", "psql")])
    print(f"Your turn 1: 4 + 4 + {len('user chetan ')} + 14 + 22 + 1 = "
          f"{len(s)} bytes")
    print("Your turn 2: periodic: 2,000 × 10 = 20,000 at worst; group "
          "commit: 0, every answer waited for its sync")
    t = "x" * 200
    print(f"Your turn 3: 4 + 4 + 1 + 8 + 200 = {len(log_entry(7, t))} bytes")


if __name__ == "__main__":
    main()
