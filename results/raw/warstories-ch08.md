# War stories, chapter 8

## 1. One phone kept the loop for 3 seconds

What happened: the first crowd of 1,000 phones against the callback desk, with no register, gave a median of 6.4 ms
back but a highest of 3,006 ms: one phone, or a few, waited the whole 3-second run for a receipt. mio-echo and the
async desk, same crowd, had highest times of 67 ms and 35 ms.

Cause: `on_writable` called `on_readable` straight away after writing a receipt, and `Loop::call_due` called every
callback that was asked for during the turn, in the same turn. A phone whose next message had already arrived was
read, answered and read again inside one turn, and the turn did not end while that phone kept sending. The other lit
lines waited.

Fix: `Loop::soon` puts the callback on the next turn's list, and that turn does not sleep (`runtime.rs`, `turn` waits
0 ms when callbacks are due). `on_writable` asks for step 1 with `soon`. The highest time in the same crowd fell to
16 ms. The chapter tells this in section 8.4.

## 2. The Mac ran out of ports for a phone's own end

What happened: the first full pass on the Mac stopped at the first crowd of 10,000 phones with `mela: error:
127.0.0.1:2300: Invalid argument (os error 22)`, after about 8,400 phones had connected.

Likely cause: a phone's own end takes one of the Mac's 16,384 ports from 49152 to 65535, and keeps it for 30 seconds
after its call ends (chapter 4). The ten crowds of 1,000 just before, and the referee's fifteen, had used most of them.
Which call returned EINVAL was not traced; with a rest before each large crowd the error has not come back.

Fix: `run.sh` counts the phones since its last rest, and rests 35 s before a run that would take the count past
12,000 (`room`). The 10,000-phone crowds now each start after a rest.

## 3. The crowd talked while it was still connecting

What happened: in the first 10,000-phone crowd that got through, the desk's report showed 3,382, then 6,487, then
8,381 phones on the line: the phones that had connected started sending 200 ms after the crowd began, while the
rest were still calling. The 5 seconds measured a crowd that grew.

Fix: `messages::crowd` connects every phone first, then starts all of them together, 200 ms after the last call.
Chapter 7's crowds were of 8 and 16 phones, which connect in well under 200 ms; their numbers are unaffected.

## 4. A blank line after every register line

What happened: the test `both_desks_give_every_receipt` found 80 lines in the register for 40 messages.

Cause: the `--no-sync` path added a newline to every message, and Gudiya's announcement already ends with one.

Fix: the same rule as chapter 7's `register_line`: add a newline only if the message has none.

## 5. A loop in the trace that served nobody

What happened: the first strace of `mela desk --async` in the VM began with two `epoll_create1` calls, two eventfds
and a socket on file descriptor 8 that no phone had called.

Cause: the desk worked out the size of a phone's future at start-up by building one, with a loop, a listener and a
phone of its own, then dropping them.

Fix: the desk says the size when its first phone calls, from that phone's own future (`take_calls`); the test
`a_phone_task_is_small` still builds one to check it.

## 6. strace made one phone keep the loop

Under `strace -f -c`, 100 phones for 3 seconds: only 6 `epoll_pwait` calls in each server (mio-echo and
`mela desk --async`), and Chetan's slowest message took 3,018 ms, the whole run; without strace the slowest was about
30 ms. strace stops the server at every call, so a phone's next message is always there when the server reads again,
and neither server ever hears "not now" on the line it is serving. Kept in the chapter (8.10) as the reason Tokio has
a budget (tokio/src/task/coop/mod.rs, `Budget(Some(128))`); mela's desk has none yet.
