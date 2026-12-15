# War stories, chapter 5

## 1. The input buffer that grew past its bound

What happened: in the first full pass of the capped slow-phone run (`--cap 65536`, the pause), one of five runs
reported "in input buffers 126856 bytes", more than the 30,723 + 65,536 = 96,259 that section 5.7's sum allows.

Cause: the loop took whole messages, wrote until "not now", and stopped. A write that freed room in the queue left
it below the cap while whole messages were still waiting in the input buffer, so the loop switched reading back on,
and the next read added up to 64 KiB on top of them.

Fix: the loop now takes messages again after every write, until the queue is full or no whole message is left
(`mela/src/messages.rs`, `serve`), and a `debug_assert!` checks that a phone that is read again has less than one
message waiting. The runs in the chapter are from the fixed loop; the largest input buffer in them is the one section
5.7 quotes.

## 2. Linux took the whole reply

What happened: the first VM pass of the slow-motion run failed `run.sh`'s check for "not now": with SO_SNDBUF asked at
8,192 (16,384 given), one `sendto` of the photo's 30,724-byte reply returned 30,724. The Mac, at 8,192, returned
8,192 and then EAGAIN.

What was tried: asking for a small SO_RCVBUF on the phone after it connected (a trial `--rcvbuf` option on `mela
weak`); Linux still took all 30,724 in one call, and the option was taken out again.

What the chapter does: it states the difference as measured (section 5.8) and does not explain Linux's accounting,
which these runs did not prove. The VM's partial writes come from the slow phone instead, under strace
(`results/raw/ch05-vm-trace.txt`), where the kernel's room fills after about 1.9 MB.

## 3. The report counted writable lines before it counted the lines

What happened: a report line of the always-writable server said "14256818 lines looked at (14257723 for writing,
...)": more lines lit for writing than lines looked at.

Cause: the loop stored its wake-up and line counts once per wake-up, after serving, but added to the "for writing"
counts as it went; the report thread read them in between.

Fix: all four counts are kept in the loop and stored together after each wake-up. The chapter's results are from the
fixed counter.

## 4. Port 2300 was taken

What happened: a full pass stopped with "Address already in use" on 127.0.0.1:2300: another checkout of the book,
on the same Mac, was running chapter 4's server on the same port at that moment.

Fix: none in the code. The run waited until the port had been free for 20 s and was started again.
