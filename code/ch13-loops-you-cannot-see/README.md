# Chapter 13: Loops you cannot see: Go, Java and Erlang

This folder holds chapter 13's scripts and Karan's register in Go (`karan-sync/`). mela gets no new code in this
chapter; its version is 0.13.0. The servers it measures are the referees, each the shortest echo server we could
write in its language, each in a folder of its own under `referees/`:

- `referees/go-echo/echo.go`: Go, a goroutine per phone;
- `referees/java-echo/EchoNio.java`: Java's NIO, one thread and one `Selector`;
- `referees/java-echo/EchoVirtual.java`: Java's virtual threads, one per phone;
- `referees/erlang-echo/echo.erl`: Erlang, a process per phone, its socket `{active, once}`;
- `referees/tokio-echo/`: Tokio 1.54.2, a task per phone (it downloads Tokio the first time it is built).

Every one of them echoes what it reads, listens on 127.0.0.1 (port 2390 on the Mac, 10000 in the lab VM, and the
ports above it with a second argument), and prints once a second what it holds.

- `README.md`: the chapter's commands as numbered steps (below).
- `byhand.py`: every number the chapter works out by hand, worked out again in Python (standard library only).
  Optional: `python3 ch13-loops-you-cannot-see/byhand.py` from the `code` folder; `--answers` adds the answers to
  "Your turn".
- `run.sh`: reruns every step and saves its output in `results/raw/ch13-*.txt` (the lab VM's in
  `results/raw/ch13-vm-*.txt`). It is for the author and the verifiers; you do not need it.

Steps 1 to 5 run on your Mac, from the `code` folder, and need Go (`brew install go`, or the installer from
go.dev; the book used Go 1.26.0 on the Mac). Java and Erlang are not needed on the Mac. Steps 6 to 10 run inside the
lab VM, `mela-lab`, from `~/work/scale-book/code`, after the lab script's `go`, `java` and `erlang` parts.
Ctrl-C stops a server. Start the server first, then the phones.

On Linux without the lab VM (your own Linux machine), add the three runtimes with the lab script:
`sudo sh code/lab/inside-lab-vm-setup.sh go java erlang` (Ubuntu's `golang-go`, `openjdk-25-jdk-headless` and
`erlang-base`), and run every step there as written.

```
# Step 1 (13.1): Go's echo server, and 10,000 phones. Terminal 1:
mkdir -p lab/out/ch13
(cd referees/go-echo && go build -o ../../lab/out/ch13/go-echo .)
lab/out/ch13/go-echo 2390
# terminal 2 (ulimit -n: the Mac's shell starts at 256 open files):
ulimit -n 30000
cargo run -q --release -- load --port 2390 --phones 10000 --hold 6
# meanwhile, terminal 3: the server's memory and its threads
ps -o rss= -p $(pgrep go-echo); ps -M -p $(pgrep go-echo) | tail -n +2 | wc -l

# Step 2 (13.1): the same phones against mela's own loop (chapter 4) and
# against Tokio, one server at a time, in terminal 1:
cargo run -q --release -- echo --kqueue --port 2390
(cd referees/tokio-echo && cargo build --release) && ../target/release/tokio-echo 2390

# Step 3 (13.4): where Go's threads wait. Terminal 1: lab/out/ch13/go-echo 2390
# terminal 2:
cargo run -q --release -- crowd --port 2390 --phones 100 --for 4
# terminal 3, while they talk:
sample $(pgrep go-echo) 2 -file lab/out/ch13/sample.txt

# Step 4 (13.5): Karan's register in Go: N goroutines, each writing and
# syncing its own file, 2,000 lines in all
(cd ch13-loops-you-cannot-see/karan-sync && go build -o ../../lab/out/ch13/karan-sync .)
mkdir -p lab/out/ch13/reg
lab/out/ch13/karan-sync lab/out/ch13/reg 1 2000
lab/out/ch13/karan-sync lab/out/ch13/reg 1000 2
rm -r lab/out/ch13/reg
```

```
# Step 5 (13.8): chapter 12's crowd against mela's desk, Go and Tokio, one
# server at a time, in terminal 1:
cargo run -q --release -- desk --port 2390
lab/out/ch13/go-echo 2390
../target/release/tokio-echo 2390
# terminal 2 (PID: pgrep -n mela, pgrep go-echo or pgrep tokio-echo). The
# Mac's ports for the phones' end of each line wait 30 s after a run: rest
# that long between two runs.
ulimit -n 30000
cargo run -q --release -- load --echo --port 2390 --phones 10000 --every 1000 --busy 1000 --for 10 --threads 4 --watch PID
```

Inside the lab VM, after `sh code/lab/linux-box.sh setup go java erlang` on the Mac (Go, Java and Erlang from
Ubuntu's packages; the open-file limit is chapter 0's), then `sh code/lab/linux-box.sh shell` and `cd
~/work/scale-book/code` after the copy that "Before you start" describes:

```
# Step 6 (13.3): the versions, and the servers built
go version; java -version; erl -noshell -eval 'io:format("~s~n", [erlang:system_info(otp_release)]), halt().'
mkdir -p lab/out/ch13/java lab/out/ch13/erlang
(cd referees/go-echo && go build -o ../../lab/out/ch13/go-echo .)
javac -d lab/out/ch13/java referees/java-echo/EchoNio.java referees/java-echo/EchoVirtual.java
erlc -o lab/out/ch13/erlang referees/erlang-echo/echo.erl
(cd referees/tokio-echo && cargo build --release)

# Step 7 (13.3, 13.6, 13.7): each server under strace, one at a time, in
# terminal 1 (every thread's calls, with the thread's id and the time):
strace -f -tt -o go.trace lab/out/ch13/go-echo 10000
strace -f -tt -o nio.trace java -cp lab/out/ch13/java EchoNio 10000
strace -f -tt -o virtual.trace java -cp lab/out/ch13/java EchoVirtual 10000
strace -f -tt -o erlang.trace erl -noshell -pa lab/out/ch13/erlang -s echo main 10000
# terminal 2: one phone, three messages, the third 200 ms after the others
cargo run -q --release -- call --port 10000 --framed --times 2 --every 200
# then Ctrl-C in terminal 1, and read the trace from the accept on

# Step 8 (13.6, 13.7): every call a server makes while 5,000 phones send a
# message a second for 5 s. Terminal 1: a server as in step 7, without
# strace (port 10000; tokio: ../target/release/tokio-echo 10000; mela:
# cargo run -q --release -- desk --port 10000). Terminal 2 (PID: as in
# step 10), then Ctrl-C it after the phones are done:
sudo strace -f -c -p PID
# terminal 3:
cargo run -q --release -- load --echo --port 10000 --phones 5000 --from-ips 8 --every 1000 --for 5 --quiet 0
# and which threads wait in epoll_pwait, the same way:
sudo strace -f -e trace=epoll_pwait -o waits.trace -p PID

# Step 9 (13.5): Karan's register in Go, in the VM
(cd ch13-loops-you-cannot-see/karan-sync && go build -o ../../lab/out/ch13/karan-sync .)
mkdir -p lab/out/ch13/reg && lab/out/ch13/karan-sync lab/out/ch13/reg 1000 2 && rm -r lab/out/ch13/reg

# Step 10 (13.8): a hundred thousand phones, from 64 addresses, against
# each server in turn (terminal 1 as in step 8). PID: pgrep go-echo,
# pgrep -n java, pgrep beam.smp, pgrep tokio-echo or pgrep -n mela.
cargo run -q --release -- load --echo --port 10000 --phones 100000 --from-ips 64 --every 10000 --busy 10000 --for 10 --threads 4 --watch PID
```

The counts of step 8 come from `sudo strace -f -c -p PID`, as in chapter 12: Ubuntu lets a user trace only the
programs that user starts under strace, so attaching to a server that is already running needs sudo (inside the VM
only).
