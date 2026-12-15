# War stories, chapter 1 (the author's Mac, 2026-12-14)

1. **The second phone went first.** In an early try of the two-phone run, phone 1 (`mela call --hold 3`) was
   started half a second before phone 2, yet the server's log showed phone 2 accepted first and served at once.
   Cause: the first start of a freshly built binary on macOS took longer than half a second (the system checks a
   new program before its first run), so phone 2's process overtook phone 1's. Fix in `run.sh`: start phone 2 only
   after phone 1's log says `holding`, not after a fixed sleep.
2. **Too many open files at 253.** With a new terminal's limit of 256 open files, Chetan's tool opened 253 phones
   and then got `Too many open files (os error 24)` for the other 747 (253 + its 3 standard files = 256); a server
   started under the same limit stopped with `mela: error: Too many open files (os error 24)` after `accept` failed.
   Saved as `ch01-too-many.txt`; the README's step 9 raises the limit with `ulimit -n 20000` in the terminal that
   runs each program.
3. **Ports still busy after a run.** A connection that has been hung up keeps its port number for 30 s on macOS
   (`net.inet.tcp.msl` is 15,000 ms, research/lab-probe.md section 1.1), and Chetan's tool uses one port number per
   phone from a range of 16,384. Five 10,000-phone runs back to back would run out of free numbers, so `run.sh`
   waits 35 s between them. Not in the chapter's text (the term is not on its ledger); the README says to wait 30
   seconds before repeating step 9.
4. **Chetan's time grows faster than the phones.** 1,000 phones were up in 0.132 s (median of five), 10,000 in
   3.490 s: 26.4 times as long for 10 times the phones, while starting a thread stayed near 8 µs and the server's
   memory grew in a straight line. The server's log shows the arrival rate falling during a run (4,131 phones in the
   first 2 s, 1,112 in the last full second). Cause not proved. The lab probe saw this Mac's connections slow near
   10,000 with a server that used no threads at all, and suspected the network-filter software it cannot pause
   without admin rights (research/lab-probe.md section 1.2, unconfirmed). The chapter says the runs cannot say why.
5. **What the 2.19 MiB per thread is made of.** `ps` showed the virtual size growing by exactly 2,241,776 KiB per
   1,000 threads in all ten runs. `vmmap -summary` (no sudo) on an idle server and at 1,000 threads, compared by
   hand: `Stack` grew 2.0 GiB (2 MiB a thread, Rust's default), `Stack Guard` 16 KiB a thread, `Untagged
   (reserved)` about 125 KiB a thread, `Untagged` 16 KiB a thread, plus some malloc regions; `page table in kernel`
   grew from 272 KiB to 1,378 KiB, kernel memory that `ps` does not count. That comparison was a one-off check in a
   scratch folder, not saved by `run.sh`, so the chapter names only the stack and its guard and says the rest is in
   regions `vmmap` lists separately.
6. **Memory not handed back.** After all 10,000 phones hung up and their threads ended, the server's resident size
   stayed at 27,024 KiB, against 2,096 KiB before the run (`ch01-threads-10000.txt`, the last report line). Not used
   in the chapter.
