#!/usr/bin/env python3
"""Chapter 8, "One library, two kernels": every number the chapter works
out by hand, worked out again. Python's standard library only (3.9 or
newer), so that a bug in mela's Rust cannot both make a number and
confirm it.

    python3 ch08-one-library/byhand.py             (from the code folder)
    python3 ch08-one-library/byhand.py --answers   (adds "Your turn")

One line per step, in the order the chapter shows them, each labelled with
its section. A line that starts from a measurement names its results file.
"""
import os
import re
import sys

RAW = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..",
                   "results", "raw")
STACK = 2 * 1024 * 1024          # Rust's stack for a new thread: 2 MiB
THREAD_RESIDENT_KIB = 18.48      # chapter 1: a thread per phone, the Mac
KERNEL_BYTES = 4225              # chapter 1: the kernel's memory a connection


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


def first_run(text, style, phones):
    """Run 1's line for a style and a number of phones: the resident
    memory before and with the phones on, in KiB."""
    m = re.search(r"^" + style + ", " + str(phones) + r" phones, run 1: .*"
                  r"resident (\d+) KiB before, (\d+) KiB", text, re.M)
    return int(m.group(1)), int(m.group(2))


def phone_state():
    """Karan's Phone, field by field (desk.rs), then RefCell and Rc."""
    socket, fd = 4, 4                  # a file descriptor each, 4 bytes
    inbuf = 24 + 8 + 8                 # a Vec (pointer, room, length), two counts
    queue = 32 + 8 + 8                 # a VecDeque (pointer, room, front, length), two counts
    phone = socket + fd + inbuf + queue
    refcell = phone + 8                # RefCell's count of borrows
    rc = refcell + 2 * 8               # Rc's two counts
    return socket, fd, inbuf, queue, phone, refcell, rc


def task_extra():
    """The executor's own bytes for one task (executor.rs, task_bytes)."""
    place = 16 + 8                     # the boxed future (two words) and the waker's Arc
    waker = 8 + 8 + 8                  # its number, the flag (8 with padding), the queue's Arc
    counts = 2 * 8                     # the waker's Arc keeps two counts
    return place, waker, counts, place + waker + counts


def main():
    answers = "--answers" in sys.argv[1:]

    # §8.1: what names a kernel, and what does not.
    if have("ch08-cfg.txt"):
        t = raw("ch08-cfg.txt")
        rows = re.findall(r"^mela/src/(\S+): (\d+) lines that name a kernel", t, re.M)
        zero = [f for f, n in rows if n == "0"]
        rest = [(f, int(n)) for f, n in rows if n != "0"]
        print(f"§8.1 lines that name a kernel (ch08-cfg.txt): "
              + " + ".join(f"{n} in {f}" for f, n in rest)
              + f" = {sum(n for _, n in rest)}; in {', '.join(zero)}: 0")

    # §8.8: Karan's state for one phone.
    socket, fd, inbuf, queue, phone, refcell, rc = phone_state()
    print(f"§8.8 Karan's phone: socket {socket} + fd {fd} + input buffer {inbuf} "
          f"+ write queue {queue} = {phone} bytes; + RefCell's 8 = {refcell}; "
          f"+ Rc's two counts 16 = {rc} bytes")
    if have("ch08-sizes.txt"):
        said = re.search(r"callbacks: (\d+) bytes", raw("ch08-sizes.txt")).group(1)
        print(f"§8.8 mela says (ch08-sizes.txt): {said} bytes; by hand {rc}")

    # §8.8: one task, against one thread.
    place, waker, counts, extra = task_extra()
    print(f"§8.8 the task's own bytes: its place {place} + its waker {waker} "
          f"+ the waker's two counts {counts} = {extra}")
    future = 352
    if have("ch08-sizes.txt"):
        future = int(re.search(r"its future is (\d+) bytes",
                               raw("ch08-sizes.txt")).group(1))
    task = future + extra
    print(f"§8.8 one task: future {future} + {extra} = {task} bytes "
          "(ch08-sizes.txt)")
    print(f"§8.8 a thread's stack: 2 MiB = 2 × 1,024 × 1,024 = {g(STACK)} bytes; "
          f"{g(STACK)} / {task} = {g(STACK / task)} tasks")
    # Rounded to whole bytes, as the chapter prints it and works with it.
    resident = round(THREAD_RESIDENT_KIB * 1024)
    print(f"§8.8 a thread per phone, resident (chapter 1): 18.48 KiB = "
          f"18.48 × 1,024 = {g(resident)} bytes; {g(resident)} / {task} = "
          f"{g(resident / task, 1)}")

    # §8.9: the crowd: memory a phone, and time back from the rate.
    if have("ch08-crowd.txt"):
        t = raw("ch08-crowd.txt")
        before, on = first_run(t, "callbacks", 1000)
        per = (on - before) * 1024 / 1000
        print(f"§8.9 callbacks, 1,000 phones, run 1 (ch08-crowd.txt): "
              f"({g(on)} − {g(before)}) KiB × 1,024 / 1,000 = {g(per)} bytes a phone")
        for style in ("callbacks", "async"):
            for n in (1000, 10000):
                what = f"{style}, {n} phones"
                if what + ", messages a second" not in t:
                    continue
                rate = all_runs(t, what + ", messages a second")[0]
                med = all_runs(t, what + ", median time back")[0]
                mem = all_runs(t, what + ", memory a phone")[0]
                print(f"§8.9 {what}: {g(n)} phones / {g(rate, 1)} a second = "
                      f"{n / rate * 1000:.1f} ms; the median time back was "
                      f"{med:.1f} ms; memory {g(mem)} bytes a phone")
    if have("ch08-vm-hold.txt"):
        t = raw("ch08-vm-hold.txt")
        for style in ("callbacks", "async"):
            what = f"{style}, 100000 phones, memory a phone"
            if what in t:
                mem = all_runs(t, what)[0]
                print(f"§8.9 the VM, {style}, 100,000 quiet phones "
                      f"(ch08-vm-hold.txt): {g(mem)} bytes a phone; "
                      f"× 100,000 = {g(mem * 100000 / 1024 / 1024, 1)} MiB; the "
                      f"kernel's {g(KERNEL_BYTES)} a connection is "
                      f"{KERNEL_BYTES / mem:.1f} times that")

    # §8.10: the referee.
    if have("ch08-referee.txt"):
        t = raw("ch08-referee.txt")
        mio = all_runs(t, "mio, messages a second")[0]
        for who in ("callbacks", "async"):
            r = all_runs(t, f"{who}, messages a second")[0]
            print(f"§8.10 {who} against mio (ch08-referee.txt): {g(r, 1)} / "
                  f"{g(mio, 1)} = {r / mio:.2f}")

    if not answers:
        return
    print("-- answers --")
    # 1. Karan adds a count of receipts, 8 bytes, to every Phone.
    bigger = rc + 8
    print(f"Your turn 1: {rc} + 8 = {bigger} bytes a phone; × 10,000 = "
          f"{g(bigger * 10000)} bytes, about {bigger * 10000 / 1024 / 1024:.2f} MiB")
    # 2. Time back for 10,000 phones from the rate alone.
    if have("ch08-crowd.txt"):
        t = raw("ch08-crowd.txt")
        what = "async, 10000 phones"
        if what + ", messages a second" in t:
            rate = all_runs(t, what + ", messages a second")[0]
            med = all_runs(t, what + ", median time back")[0]
            print(f"Your turn 2: 10,000 / {g(rate, 1)} = {10000 / rate * 1000:.1f} ms; "
                  f"measured {med:.1f} ms")
    # 3. Tasks in the memory chapter 1's 10,000 threads held.
    threads = 10000 * resident
    print(f"Your turn 3: 10,000 × {g(resident)} = {g(threads)} bytes; / {task} = "
          f"{g(threads / task)} tasks")


if __name__ == "__main__":
    main()
