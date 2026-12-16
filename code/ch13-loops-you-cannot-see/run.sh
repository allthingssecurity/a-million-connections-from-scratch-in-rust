#!/bin/sh
# Chapter 13, "Loops you cannot see: Go, Java and Erlang": reruns every run
# the chapter quotes, each into results/raw/ch13-NAME.txt (the lab VM's into
# results/raw/ch13-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch13-loops-you-cannot-see/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=karan)
#   sh code/ch13-loops-you-cannot-see/run.sh mac    the Mac only
#   sh code/ch13-loops-you-cannot-see/run.sh vm     inside the lab VM (the
#                                       Mac part runs it there with
#                                       linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs (mela with
# cargo, the Go programs with `go build -p 2`, and in the VM the Java and
# Erlang servers with javac and erlc) into code/lab/out/ch13. Every server
# listens on 127.0.0.1 (the Mac: port 2390; the VM: 10000 and up) and is
# stopped even when a step fails (the trap). The Mac needs Go; Java and
# Erlang run only in the VM. The side-by-side is chapter 12's, with the
# same tool and the same settings (mela load --echo), so that its numbers
# stand next to chapter 12's. About 25 minutes on the Mac and 40 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch13
SLUG=ch13-loops-you-cannot-see
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-5}
ONLY=${ONLY:-}
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PORT=$PORT_SPARE PRE=$CH ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT PRE=$CH-vm ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac

listening() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$1" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport = :$1 )" | grep -q .
  fi
}
busy() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport >= :$PORT and sport < :$((PORT + 100)) )" | grep -q .
  fi
}
PIDS=
cleanup() {
  for p in $PIDS; do kill -9 "$p" 2>/dev/null || true; done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  rm -rf "$SCRATCH/reg"
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

# --- the builds: mela (a copy, so that another build of the shared target
# cannot change it under a run), the Go programs, and in the VM Java's and
# Erlang's servers ---
nice -n 19 cargo build -q --release -j 2
MELA=$SCRATCH/mela
cp "$CARGO_TARGET_DIR/release/mela" "$MELA"
(cd referees/go-echo && nice -n 19 go build -p 2 -o "$SCRATCH/go-echo" .)
(cd referees/tokio-echo && nice -n 19 cargo build -q --release -j 2)
TOKIO=$SCRATCH/tokio-echo
cp "$CARGO_TARGET_DIR/release/tokio-echo" "$TOKIO"
(cd "$SLUG/karan-sync" && nice -n 19 go build -p 2 -o "$SCRATCH/karan-sync" .)
if [ $OS = vm ]; then
  mkdir -p "$SCRATCH/java" "$SCRATCH/erlang"
  nice -n 19 javac -d "$SCRATCH/java" referees/java-echo/EchoNio.java referees/java-echo/EchoVirtual.java
  nice -n 19 erlc -o "$SCRATCH/erlang" referees/erlang-echo/echo.erl
fi

machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GiB"
  else
    echo "the lab VM: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs, $(free -g | awk '/^Mem/ {print $2}') GiB"
  fi
}
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(go version | cut -d ' ' -f 3), $(date -u +%Y-%m-%d)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }
# wait_for FILE TEXT [TENTHS]: until FILE has TEXT, at most TENTHS tenths
# of a second (600: a minute).
wait_for() {
  i=0
  until grep -q "$2" "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le "${3:-600}" ] || { echo "$CH: no '$2' in $1" >&2; tail -n 5 "$1" >&2; exit 1; }
    sleep 0.1
  done
}
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
lowest() { sort -n "$1" | head -n 1; }
highest() { sort -n "$1" | tail -n 1; }
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(lowest "$1") to $(highest "$1"))"
}
# What a process holds, by the kernel's count: resident memory in KiB, its
# threads, and the CPU seconds it has used.
rss() {
  if [ $OS = mac ]; then ps -o rss= -p "$1" | tr -d ' '
  else awk '/^VmRSS/ {print $2}' "/proc/$1/status"; fi
}
threads() {
  if [ $OS = mac ]; then ps -M -p "$1" | tail -n +2 | wc -l | tr -d ' '
  else ls "/proc/$1/task" | wc -l | tr -d ' '; fi
}
cpu() {
  if [ $OS = mac ]; then
    ps -o time= -p "$1" | awk -F: '{printf "%.2f", $1 * 60 + $2}'
  else
    awk -v t="$(getconf CLK_TCK)" '{printf "%.2f", ($14 + $15) / t}' "/proc/$1/stat"
  fi
}
# server NAME: one referee or mela, in the background, listening on $PORT
# and the $NP - 1 ports above it; its log in $SCRATCH/server.log. With
# TRACE_ON set (the VM), under strace with those options, into
# $SCRATCH/strace.txt.
NP=1
run_server() {
  case $1 in
    mela) set -- "$MELA" echo --$KERNEL --port "$PORT" --ports "$NP" ;;
    desk) set -- "$MELA" desk --port "$PORT" ;;
    go) set -- "$SCRATCH/go-echo" "$PORT" "$NP" ;;
    tokio) set -- "$TOKIO" "$PORT" "$NP" ;;
    nio) set -- java -cp "$SCRATCH/java" EchoNio "$PORT" "$NP" ;;
    virtual) set -- java -cp "$SCRATCH/java" EchoVirtual "$PORT" "$NP" ;;
    erlang) set -- erl -noshell -pa "$SCRATCH/erlang" -s echo main "$PORT" "$NP" ;;
  esac
  # exec: $! is the server itself (or strace), not a shell around it.
  if [ -n "${TRACE_ON:-}" ]; then exec strace $TRACE_ON -o "$SCRATCH/strace.txt" "$@"; fi
  exec "$@"
}
server() {
  : >"$SCRATCH/server.log"
  run_server "$1" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  i=0
  until listening "$PORT"; do
    i=$((i + 1))
    [ $i -le 300 ] || { echo "$CH: $1 did not start" >&2; cat "$SCRATCH/server.log" >&2; exit 1; }
    sleep 0.1
  done
  sleep 1
  # The process that listens: the server itself, even when a wrapper (erl,
  # or strace) started it.
  if [ $OS = mac ]; then
    SPID=$(lsof -nP -t -iTCP:"$PORT" -sTCP:LISTEN | head -n 1)
  else
    SPID=$(ss -Htlnp "( sport = :$PORT )" | sed -n 's/.*pid=\([0-9]*\).*/\1/p' | head -n 1)
  fi
  PIDS="$PIDS $SPID"
}
stop_server() {
  # Under strace: the server first, so that strace writes what it saw.
  kill -9 "$SPID" 2>/dev/null || true
  for c in $(pgrep -P "$SERVER" 2>/dev/null); do kill -9 "$c" 2>/dev/null || true; done
  kill "$SERVER" 2>/dev/null || true
  for p in $PIDS; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done
  PIDS=
}
# room N: before N new connections on the Mac, wait until the ports for a
# phone's own end have room (each waits 30 s after its call, chapter 4),
# counting every program's; in the VM, until no line of an earlier run
# holds the server's port (chapter 12's room).
room() {
  if [ $OS = vm ]; then
    i=0
    while ss -Htan "( sport = :$PORT )" | grep -v '^LISTEN' | grep -q . && [ $i -lt 90 ]; do
      sleep 1; i=$((i + 1))
    done
    return 0
  fi
  i=0
  while [ $(($(netstat -an -p tcp | awk '{n = split($4, a, "."); if (a[n] + 0 >= 49152) c++} END {print c + 0}') + $1)) -gt 15000 ] && [ $i -lt 60 ]; do
    sleep 5; i=$((i + 1))
  done
}
if [ $OS = mac ]; then KERNEL=kqueue; ulimit -n 30000; else KERNEL=epoll; ulimit -n 250000; fi

# --- 13.1: the versions ---
versions() {
  want versions || return 0
  { header "mela --version; go version; sysctl -n hw.pagesize (the Mac) or getconf PAGESIZE (the VM)"
    "$MELA" --version
    go version
    if [ $OS = mac ]; then echo "page size: $(sysctl -n hw.pagesize) bytes"; else echo "page size: $(getconf PAGESIZE) bytes"; fi
    if [ $OS = vm ]; then
      java -version 2>&1 | head -n 1
      javac -version 2>&1
      erl -noshell -eval 'io:format("Erlang/OTP ~s, erts ~s~n", [erlang:system_info(otp_release), erlang:system_info(version)]), halt().'
      dpkg-query -W -f '${Package} ${Version}\n' golang-go openjdk-25-jdk-headless erlang-base 2>/dev/null || true
      strace -V | head -n 1
    fi
  } >"$RAW/$PRE-version.txt"
}

# --- 13.1 and 13.4: N quiet phones, one server at a time. Chetan's tool
# calls them one after another, each sends Gudiya's 88 bytes and waits for
# them back, and holds its line. Meanwhile: the server's resident memory
# before and with the phones on, its threads, its CPU seconds, and what the
# runtime says it holds ---
crowd() {
  name=$1 n=$2
  : >"$SCRATCH/bytes"; : >"$SCRATCH/secs"; : >"$SCRATCH/cpus"
  for r in $(seq 1 "$RUNS"); do
    room "$n"
    server "$name"
    base=$(rss "$SPID"); t0=$(threads "$SPID"); c0=$(cpu "$SPID")
    sleep 1.1
    before=$(tail -n 1 "$SCRATCH/server.log")
    nice -n 5 "$MELA" load --port "$PORT" --ports "$NP" --phones "$n" --hold 6 >"$SCRATCH/load.txt" &
    LOAD=$!
    wait_for "$SCRATCH/load.txt" "holding"
    sleep 3
    held=$(rss "$SPID"); t1=$(threads "$SPID"); c1=$(cpu "$SPID")
    said=$(grep -v "phones 0," "$SCRATCH/server.log" | tail -n 1)
    wait "$LOAD" || true
    stop_server
    out=$(head -n 1 "$SCRATCH/load.txt")
    secs=$(echo "$out" | sed 's/.* in \([0-9.]*\) s$/\1/')
    per=$(awk -v a="$held" -v b="$base" -v n="$n" 'BEGIN {printf "%.0f", (a - b) * 1024 / n}')
    used=$(awk -v a="$c1" -v b="$c0" 'BEGIN {printf "%.2f", a - b}')
    echo "$name, $n phones, run $r: $out"
    echo "$name, $n phones, run $r: the server: resident $base KiB before, $held KiB holding them: $per bytes a phone; threads $t0 before, $t1 holding them; $used s of CPU while they came"
    echo "$name, $n phones, run $r: the server said, before: $before"
    echo "$name, $n phones, run $r: the server said, holding them: $said"
    echo "$per" >>"$SCRATCH/bytes"; echo "$secs" >>"$SCRATCH/secs"; echo "$used" >>"$SCRATCH/cpus"
  done
  all_runs "$SCRATCH/secs" "$name, $n phones, Chetan's time" s
  all_runs "$SCRATCH/bytes" "$name, $n phones, memory a phone" bytes
  all_runs "$SCRATCH/cpus" "$name, $n phones, the server's CPU while they came" s
}
hold() {
  want hold || return 0
  if [ $OS = mac ]; then
    { header "mela load --port 2390 --phones 10000 --hold 6, against mela echo --kqueue --port 2390, go-echo 2390 and tokio-echo 2390 (Tokio 1.54.2), one at a time; ps -o rss=,time= and ps -M for the server" timed
      for name in mela go tokio; do crowd "$name" 10000; done
    } >"$RAW/$PRE-hold.txt"
  fi
}

# --- 13.8: side by side, chapter 12's way: N phones on the line, quiet
# for 3 s, then each one message every EVERY ms for 10 s, then a tenth of
# them sending again as soon as answered for 10 s; the server's memory, CPU
# and threads read between the parts (mela load --echo --watch) ---
field() { grep -e "$2" "$1" | head -n 1 | sed -n "$3"; }
side() {
  want side || return 0
  if [ $OS = mac ]; then
    phones=10000 every=1000 busyn=1000 from= who="desk go tokio"
  else
    phones=100000 every=10000 busyn=10000 from="--from-ips $BOX_SOURCE_IPS"
    who="desk go tokio nio virtual erlang"
  fi
  { header "SERVER on port $PORT; mela load --echo --port $PORT --phones $phones $from --every $every --busy $busyn --for 10 --threads 4 --watch PID ($RUNS runs each)" timed
    for name in $who; do
      for m in conn kib steady_cpu steady_p50 busy_rate busy_p50 busy_cpu threads; do : >"$SCRATCH/$m"; done
      for r in $(seq 1 "$RUNS"); do
        room "$phones"
        server "$name"
        "$MELA" load --echo --port "$PORT" --phones "$phones" $from --every "$every" \
          --busy "$busyn" --for 10 --threads 4 --watch "$SPID" >"$SCRATCH/load.txt"
        said=$(grep -v -e "phones 0," -e "listening" "$SCRATCH/server.log" | tail -n 1)
        stop_server
        sed "s/^/$name, run $r: /" "$SCRATCH/load.txt"
        [ -z "$said" ] || echo "$name, run $r: the server said at the end: $said"
        f=$SCRATCH/load.txt
        field "$f" 'all in' 's/.*all in \([0-9.]*\) s.*/\1/p' >>"$SCRATCH/conn"
        field "$f" 'bytes a phone' 's/.*: \([0-9-]*\) bytes a phone.*/\1/p' >>"$SCRATCH/kib"
        field "$f" 'quiet phones' 's/.*; \([0-9]*\) threads*$/\1/p' >>"$SCRATCH/threads"
        field "$f" 'server, steady' 's/.*steady: \([0-9.]*\)% of one core.*/\1/p' >>"$SCRATCH/steady_cpu"
        field "$f" 'steady: each back' 's/.*median \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/steady_p50"
        field "$f" 'count: busy, for' 's/.*answered (\([0-9.]*\) a second).*/\1/p' >>"$SCRATCH/busy_rate"
        field "$f" 'busy: each back' 's/.*median \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/busy_p50"
        field "$f" 'server, busy' 's/.*busy: \([0-9.]*\)% of one core.*/\1/p' >>"$SCRATCH/busy_cpu"
      done
      all_runs "$SCRATCH/conn" "$name: all $phones connected and answered once, in" s
      all_runs "$SCRATCH/kib" "$name: the server's own memory a quiet phone" bytes
      all_runs "$SCRATCH/threads" "$name: the server's threads" ""
      all_runs "$SCRATCH/steady_cpu" "$name: steady, $phones messages every $every ms, the server's CPU" "% of one core"
      all_runs "$SCRATCH/steady_p50" "$name: steady, each back in, median" ms
      all_runs "$SCRATCH/busy_rate" "$name: busy, $busyn phones, messages a second" "a second"
      all_runs "$SCRATCH/busy_p50" "$name: busy, each back in, median" ms
      all_runs "$SCRATCH/busy_cpu" "$name: busy, the server's CPU" "% of one core"
    done
  } >"$RAW/$PRE-side.txt"
}
# --- 13.3, 13.6, 13.7: one phone in slow motion, under strace (the VM):
# each server from its start; one phone sends a message as it connects,
# another at once and a third 200 ms later, when the server has nothing to
# read and waits. The calls from the accept to the close: the phone's own,
# every epoll_ctl and every epoll_pwait that found a line lit, each with its
# thread's id. With -f, a call
# that another thread interrupts is printed in two pieces ("unfinished",
# then "resumed"); merged here into one line, with the time it returned ---
trace() {
  want trace || return 0
  [ $OS = vm ] || return 0
  { header "strace -f -tt -o FILE SERVER; mela call --port $PORT --framed --times 2 --every 200 (one phone, three messages of 92 bytes: two at once, the third 200 ms later)"
    for name in go virtual nio erlang; do
      : >"$SCRATCH/strace.txt"
      TRACE_ON="-f -tt"
      server "$name"
      TRACE_ON=
      "$MELA" call --port "$PORT" --framed --times 2 --every 200 >"$SCRATCH/call.txt"
      sleep 0.5
      stop_server
      echo "== $name: $(grep -c -e ' clone3(' -e ' clone(' "$SCRATCH/strace.txt") threads started; from the accept to the close, the phone's calls, every epoll_ctl and every epoll_pwait with a line lit (thread, time, call):"
      awk '{ pid = $1 }
           / <unfinished \.\.\.>$/ { l = $0; sub(/ <unfinished \.\.\.>$/, "", l); held[pid] = l; next }
           /<\.\.\. [a-z0-9_]+ resumed>/ && (pid in held) {
             r = $0; sub(/^.*<\.\.\. [a-z0-9_]+ resumed>/, "", r)
             l = held[pid]; sub(/ [0-9:.]+ /, " " $2 " ", l); print l r; delete held[pid]; next }
           { print }' "$SCRATCH/strace.txt" |
        awk '!f && / accept4?\(.*\) = [0-9]+$/ { n = $NF; f = 1; print; next }
             f && ($0 ~ " (read|write|recvfrom|sendto|writev|readv|close)\\(" n "[,)]" || / epoll_ctl\(/ ||
                   / accept4?\(/ || (/ epoll_pwait\(/ && / = [1-9][0-9]*$/)) { print }
             f && $0 ~ " close\\(" n "\\)" { exit }' | head -n 60
      echo
    done
  } >"$RAW/$PRE-trace.txt"
}

# --- 13.3, 13.6, 13.7: every call each server makes while 5,000 phones
# send a message a second for 5 s (chapter 12's count, sudo strace -f -c
# -p PID); then, with the same phones, which threads wait in epoll_pwait ---
calls() {
  want calls || return 0
  [ $OS = vm ] || return 0
  { header "SERVER; sudo strace -f -c -p PID, then sudo strace -f -e trace=epoll_pwait -p PID, each while mela load --echo --phones 5000 --from-ips 8 --every 1000 --for 5 --quiet 0"
    for name in desk go tokio nio virtual erlang; do
      server "$name"
      sudo strace -f -c -p "$SPID" -o "$SCRATCH/calls.txt" 2>/dev/null &
      T=$!
      sleep 1
      "$MELA" load --echo --port "$PORT" --phones 5000 --from-ips 8 --every 1000 --for 5 --quiet 0 >"$SCRATCH/load.txt"
      sudo kill -INT $T 2>/dev/null || true
      wait $T 2>/dev/null || true
      echo "== $name: $(grep -e 'steady, for' "$SCRATCH/load.txt" | sed 's/.*: \([0-9]* sent, [0-9]* answered\).*/\1/'); threads $(threads "$SPID")"
      sed -n '1,2p' "$SCRATCH/calls.txt"
      sed -n '3,$p' "$SCRATCH/calls.txt" | grep -E ' (epoll_pwait|epoll_ctl|accept4|accept|read|write|writev|recvfrom|sendto|futex|fcntl|ioctl|setsockopt|getsockopt|getsockname|sched_yield|nanosleep|close)$'
      tail -n 1 "$SCRATCH/calls.txt"
      stop_server
      room 5000
      server "$name"
      sudo strace -f -e trace=epoll_pwait -p "$SPID" -o "$SCRATCH/waits.txt" 2>/dev/null &
      T=$!
      sleep 1
      "$MELA" load --echo --port "$PORT" --phones 5000 --from-ips 8 --every 1000 --for 5 --quiet 0 >/dev/null
      sudo kill -INT $T 2>/dev/null || true
      wait $T 2>/dev/null || true
      stop_server
      echo "-- $name: who waited in epoll_pwait (thread: calls, of them with lines lit; threads by calls)"
      awk '/epoll_pwait\(/ && !/resumed>/ { t[$1]++ } /= [1-9][0-9]*$/ { got[$1]++ }
           END { for (k in t) print t[k], got[k] + 0 }' "$SCRATCH/waits.txt" |
        sort -rn | awk '{printf "thread %d: %d calls, %d with lines lit\n", NR, $1, $2}'
      room 5000
    done
  } >"$RAW/$PRE-calls.txt"
}

# --- 13.8: how big one phone's future is in Tokio's server (it says so at
# its first phone; size_of_val) ---
future() {
  want future || return 0
  { header "tokio-echo $PORT; mela call --port $PORT (one phone)"
    server tokio
    "$MELA" call --port "$PORT" >/dev/null
    sleep 0.3
    stop_server
    grep "a phone's future" "$SCRATCH/server.log"
  } >"$RAW/$PRE-tokio.txt"
}

# --- 13.3: where Go's threads are while 100 phones talk: sample (the Mac,
# no administrator rights needed) ---
look() {
  want look || return 0
  [ $OS = mac ] || return 0
  { header "go-echo 2390; mela crowd --port 2390 --phones 100 --for 4; sample PID 2 (the Mac)" timed
    server go
    nice -n 5 "$MELA" crowd --port "$PORT" --phones 100 --for 4 >"$SCRATCH/crowd.txt" &
    C=$!
    sleep 1.5
    sample "$SPID" 2 -file "$SCRATCH/sample.txt" >/dev/null 2>&1
    wait "$C" || true
    echo "threads in the server: $(threads "$SPID")"
    stop_server
    cat "$SCRATCH/crowd.txt"
    # One line per thread: its samples in kevent, in read and write, and
    # asleep (in __psynch_cvwait, a thread with nothing to run, or in
    # __semwait_signal), of all its samples, and of those how many in the
    # runtime's usleep (sysmon's sleep). The count of a call is the number
    # in front of its name.
    awk 'function n_before(pat,   s) { s = $0; sub(pat ".*", "", s); sub(/.* /, "", s); return s + 0 }
         /^ *[0-9]+ Thread_/ { if (t) print t ": kevent " k ", read " r ", write " w ", asleep " s " (usleep " u "), of " all
                               t = "thread " ++n; k = r = w = s = u = 0; all = $1 }
         / kevent  \(in libsystem_kernel/ { k += n_before(" kevent  \\(in") }
         / read  \(in libsystem_kernel/ { r += n_before(" read  \\(in") }
         / write  \(in libsystem_kernel/ { w += n_before(" write  \\(in") }
         / __psynch_cvwait  \(in / { s += n_before(" __psynch_cvwait  \\(in") }
         / __semwait_signal  \(in / { s += n_before(" __semwait_signal  \\(in") }
         / runtime\.usleep_trampoline/ { u += n_before(" runtime\\.usleep_trampoline") }
         END { if (t) print t ": kevent " k ", read " r ", write " w ", asleep " s " (usleep " u "), of " all }' "$SCRATCH/sample.txt"
  } >"$RAW/$PRE-sample.txt"
}

# --- 13.5: Karan's register in Go: N goroutines, each syncing its own
# file after every line, 2,000 lines in all ---
karan() {
  want karan || return 0
  { header "karan-sync DIR N 2000/N (N goroutines, each writing and syncing 2000/N register lines; the first run of each N shown whole)" timed
    for n in 1 10 100 1000; do
      : >"$SCRATCH/secs"; : >"$SCRATCH/thr"
      for r in $(seq 1 "$RUNS"); do
        rm -rf "$SCRATCH/reg"; mkdir -p "$SCRATCH/reg"
        out=$(nice -n 5 "$SCRATCH/karan-sync" "$SCRATCH/reg" "$n" $((2000 / n)))
        echo "run $r: $out"
        echo "$out" | sed 's/.* synced in \([0-9.]*\) s.*/\1/' >>"$SCRATCH/secs"
        echo "$out" | sed 's/.*, \([0-9]*\) after$/\1/' >>"$SCRATCH/thr"
      done
      all_runs "$SCRATCH/secs" "$n goroutines, the time for 2000 lines" s
      all_runs "$SCRATCH/thr" "$n goroutines, threads started" ""
    done
    rm -rf "$SCRATCH/reg"
  } >"$RAW/$PRE-karan.txt"
}

versions
hold
future
side
look
trace
calls
karan

# --- the checks: the facts the chapter quotes are still there ---
if [ -z "$ONLY" ]; then
  grep -q "^mela 0.13.0" "$RAW/$PRE-version.txt"
  if [ $OS = mac ]; then
    [ "$(grep -c ', 10000 phones, run .*10000 phones connected, 10000 replied, 0 refused' "$RAW/$PRE-hold.txt")" -eq $((3 * RUNS)) ]
    [ "$(grep -c ', 0 refused;' "$RAW/$PRE-side.txt")" -eq $((3 * RUNS)) ]
    [ "$(grep -c ' 0 wrong answers, 0 lines lost' "$RAW/$PRE-side.txt")" -eq $((3 * RUNS)) ]
    grep -q "a phone's future: [0-9]* bytes" "$RAW/$PRE-tokio.txt"
  else
    [ "$(grep -c ', 0 refused;' "$RAW/$PRE-side.txt")" -eq $((6 * RUNS)) ]
    [ "$(grep -c ' 0 wrong answers, 0 lines lost' "$RAW/$PRE-side.txt")" -eq $((6 * RUNS)) ]
    # Go arms a line once, edge-triggered; Java's poller and Erlang's arm
    # it for one report at a time.
    sed -n '/^== go:/,/^== virtual:/p' "$RAW/$PRE-trace.txt" | grep -q 'EPOLLET'
    sed -n '/^== virtual:/,/^== nio:/p' "$RAW/$PRE-trace.txt" | grep -q 'EPOLLONESHOT'
    sed -n '/^== erlang:/,$p' "$RAW/$PRE-trace.txt" | grep -q 'EPOLLONESHOT'
    [ "$(grep -c '^== ' "$RAW/$PRE-calls.txt")" -eq 6 ]
  fi
fi
# No home folder, login name or host name in a results file.
for f in "$RAW/$PRE"-*.txt; do
  if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
    echo "$CH: $f names the home folder, the login or the host" >&2
    exit 1
  fi
done
cleanup
if busy; then echo "$CH: a server is still listening" >&2; exit 1; fi

if [ $OS = mac ]; then
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi

# --- the lab VM's part, from the Mac: copy the checkout in, run it there,
# and bring its results files back (as a tar stream on standard output).
if [ "$PART" = all ]; then
  sh "$CODE/lab/linux-box.sh" run "$BOOK" \
    "CARGO_TARGET_DIR=\$HOME/work/target RUNS=$RUNS sh code/$SLUG/run.sh vm 1>&2 &&
     tar -C results/raw -cf - \$(cd results/raw && ls $CH-vm-*)" |
    tar -C "$RAW" -xf -
  for f in "$RAW/$CH"-vm-*.txt; do
    if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
      echo "$CH: $f names the home folder, the login or the host" >&2
      exit 1
    fi
  done
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
