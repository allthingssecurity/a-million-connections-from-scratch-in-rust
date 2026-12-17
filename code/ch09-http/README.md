# Chapter 9: An HTTP/1.1 server

This folder holds chapter 9's scripts and the server's pages. The programs are in mela itself:
`mela/src/http.rs` (the parser for requests that arrive in pieces, the replies, the server on chapter 8's loop with
its idle timeout and its deadline for a request's head, and Chetan's HTTP phones), `mela/src/buffer.rs` (`InBuf`
gained `take`) and `mela/src/main.rs` (`mela http`, `mela load --http` and `mela drip`).

- `www/`: the pages `mela http` serves by default: `index.html` (the khoya-paaya front page, 394 bytes) and
  `gudiya.photo` (the 30,720-byte stand-in for Gudiya's photo, bytes 0 to 255 over and over, as since chapter 1).
- `nginx.conf`: the referee's configuration (section 9.8), for nginx run as yourself in the lab VM.
- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch09-http/byhand.py` from the `code` folder; `--answers` adds the answers to "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch09-*.txt` (the lab VM's in
  `results/raw/ch09-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 6 run on your Mac, from the `code` folder, on `127.0.0.1` port 2380 (step 1 on port 2300). Steps 7 and 8
run inside the lab VM, `mela-lab`, from `~/work/scale-book/code`. Ctrl-C stops a server. Start the server first, then
the phones. `curl`, `nc` and `ab` are part of macOS; nothing is installed on the Mac.

On Linux without the lab VM (your own Linux machine), every step runs as written. Install nginx and wrk with
`sudo apt install nginx wrk`, and stop the nginx service Ubuntu starts (`sudo systemctl disable --now nginx`), since
step 8 runs its own.

```
# Step 1 (the opening): chapter 8's desk, asked for a web page.
# Terminal 1:
cargo run -q --release -- desk --show
# terminal 2:
curl -v http://127.0.0.1:2300/

# Step 2 (9.3): the parser's tests
cargo test -q --lib http

# Step 3 (9.4 and 9.5): the server, and curl. Terminal 1:
cargo run -q --release -- http
# terminal 2:
curl -v http://127.0.0.1:2380/
curl -v http://127.0.0.1:2380/notices
curl -d 'Boy, 8 years, blue shirt, near pontoon bridge 2. Father at sector 4.' http://127.0.0.1:2380/notices
curl -H 'Transfer-Encoding: chunked' --data-binary 'Old man, white kurta, hearing aid, ghat 5.' http://127.0.0.1:2380/notices
# the list again, after the two POSTs: three notices, one a chunk
curl -s http://127.0.0.1:2380/notices
curl -s http://127.0.0.1:2380/gudiya.photo | cmp - ch09-http/www/gudiya.photo && echo the same
curl -s --path-as-is -o /dev/null -w '%{http_code}\n' http://127.0.0.1:2380/../mela/Cargo.toml
curl -i -X DELETE http://127.0.0.1:2380/notices

# Step 4 (9.5 and 9.6): one phone in slow motion: three requests in one
# write (pipelined), the photo last, the kernel's room for replies 8,192
# bytes. Terminal 1:
cargo run -q --release -- http --sndbuf 8192 --show
# terminal 2:
printf 'GET / HTTP/1.1\r\nHost: s\r\n\r\nGET /notices HTTP/1.1\r\nHost: s\r\n\r\nGET /gudiya.photo HTTP/1.1\r\nHost: s\r\nConnection: close\r\n\r\n' | nc 127.0.0.1 2380 | LC_ALL=C tr -d '\r' | grep -a -e '^HTTP' -e '^Content-Length' -e '^Transfer' -e '^Connection'

# Step 5 (9.6): keep-alive and not, with ab. Terminal 1:
cargo run -q --release -- http
# terminal 2 (wait about 35 s between runs without -k):
ab -k -n 50000 -c 100 http://127.0.0.1:2380/gudiya.photo
ab -n 5000 -c 100 http://127.0.0.1:2380/gudiya.photo
# Chetan's own HTTP phones, the same idea:
cargo run -q --release -- load --http /gudiya.photo --phones 100 --for 5

# Step 6 (9.7): slow phones. Terminal 1, the idle timeout alone, then with
# the head's deadline:
cargo run -q --release -- http --idle 10
cargo run -q --release -- http --idle 10 --header-time 10
# terminal 2 (for 1,000 phones, run `ulimit -n 20000` in both terminals
# first):
cargo run -q --release -- drip --every 60000 --for 30
cargo run -q --release -- drip --phones 1000 --every 5000 --for 40

# Step 7 (9.8): on the Mac, from the scale-book folder, with ch09 checked
# out: start the lab VM, install nginx and wrk in it (once), copy this
# checkout into it, as ~/work/scale-book, and build mela there
sh code/lab/linux-box.sh start
sh code/lab/linux-box.sh setup web
sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'
# then, in the VM: limactl shell mela-lab, then cd ~/work/scale-book/code

# Step 8 (9.8): the referee. In the VM, terminal 1, one server at a time
# (Ctrl-C between them):
../target/release/mela http --port 10000
mkdir -p ch09-http/tmp && nginx -p "$PWD/ch09-http/" -c nginx.conf -e stderr
# terminal 2, four runs: mela (port 10000) and nginx (port 10080), each
# with 100 and then 1,000 lines:
wrk -t 4 -c 100 -d 10s --latency http://127.0.0.1:10000/gudiya.photo
wrk -t 4 -c 1000 -d 10s --latency http://127.0.0.1:10000/gudiya.photo
wrk -t 4 -c 100 -d 10s --latency http://127.0.0.1:10080/gudiya.photo
wrk -t 4 -c 1000 -d 10s --latency http://127.0.0.1:10080/gudiya.photo
# The CPU-seconds (the table's last column): the server's CPU time just
# before a wrk run and just after it; the difference is the run's. For
# mela, its one process (all its threads); for nginx, its one worker
# process, the child of the master (the master only waits).
pid=$(pgrep -x mela)                    # mela
pid=$(pgrep -P "$(pgrep -o -x nginx)")  # nginx's worker
awk '{printf "%.2f CPU-seconds\n", ($14 + $15) / 100}' /proc/$pid/stat
```

When you are done for the day, stop the VM from the Mac with `sh code/lab/linux-box.sh stop`; if you go on to
chapter 10, leave it running.
