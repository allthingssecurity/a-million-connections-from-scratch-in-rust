#!/bin/sh
# Chapter 16, "A million": reruns every run the chapter quotes, each into
# results/raw/ch16-NAME.txt (the lab VM's into results/raw/ch16-vm-NAME.txt),
# and checks the facts that do not change from machine to machine. For the
# author and the verifiers; a reader's commands are in README.md.
#   sh code/ch16-a-million/run.sh        the Mac, then the lab VM
#   (one step again: ONLY=million; fewer repeats: RUNS=1)
#   sh code/ch16-a-million/run.sh mac    the Mac only
#   sh code/ch16-a-million/run.sh vm     inside the lab VM (the Mac part runs
#                                        it there with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs and runs a copy
# of mela. On the Mac it runs no load at all: everything above 10,000
# connections is the VM's (chapter 0), and the Mac part prints the Mac's
# limits, the tests and byhand.py. In the VM it changes the kernel's limits
# with code/lab/million-limits.sh: Ubuntu's own values first, then each one
# raised as the chapter meets it, and at the end `undo`, which puts back
# what the VM had before (chapter 0's limits). Servers listen on 127.0.0.1,
# ports 10000 and up, and are stopped even when a step fails (the trap).
# Every run with a million lines has a watchdog: if the VM's free memory
# (MemAvailable) falls under 1 GiB, it stops the load tool and says so.
# A runtime that takes more than 10 minutes to reach its count is stopped
# too. About 80 minutes in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch16
SLUG=ch16-a-million
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-3}
ONLY=${ONLY:-}
MILLION=${MILLION:-1000000}
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PRE=$CH ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PRE=$CH-vm ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac
PORT=$BOX_SERVER_PORT
NETTY=${NETTY:-4.2.22.Final}
NETTY_DIR=${NETTY_DIR:-$HOME/netty}
UVLOOP_VENV=${UVLOOP_VENV:-$HOME/venv-uvloop}
LIMITS="sh $CODE/lab/million-limits.sh"

busy() {
  [ $OS = vm ] || return 1
  ss -Htln "( sport >= :$PORT and sport < :$((PORT + 200)) )" | grep -q .
}
PIDS=
cleanup() {
  for p in $PIDS; do kill -9 "$p" 2>/dev/null || true; done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  pkill -9 -f "$SCRATCH/mela " 2>/dev/null || true
  rm -rf "$SCRATCH"/data-*
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
MELA=$SCRATCH/mela
cp "$CARGO_TARGET_DIR/release/mela" "$MELA"

machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GiB"
  else
    echo "the lab VM: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs, $(free -g | awk '/^Mem/ {print $2}') GiB"
  fi
}
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(sort -n "$1" | head -n 1) to $(sort -n "$1" | tail -n 1))"
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  want test && { header "cargo test -q --lib (limits, sys::limits) (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- limits:: 2>/dev/null |
      grep -E '^test (limits::|sys::limits::|result)'
  } >"$RAW/$PRE-test.txt"
  want limits && { header "mela limits (the Mac, no sudo; this shell's ulimit -n set to 30000 first)"
    (ulimit -n 30000 && "$MELA" limits)
  } >"$RAW/$PRE-limits.txt"
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  if [ -z "$ONLY" ]; then
    grep -q '^mela 0\.16\.0$' "$RAW/$PRE-version.txt"
    grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
    grep -q 'kern.maxfilesperproc): 184320$' "$RAW/$PRE-limits.txt"
    grep -q '(16384 ports)$' "$RAW/$PRE-limits.txt"
    grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
  fi
  for f in "$RAW/$PRE"-*.txt; do
    if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
      echo "$CH: $f names the home folder, the login or the host" >&2
      exit 1
    fi
  done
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
  fi
  echo "$CH: all runs match the book (results/raw/$CH-*.txt)"
  exit 0
fi

# ---------------------------------------------------------------- the VM --
# Every run raises its own open-file limit as far as the step needs: this
# shell gets 2,100,000 (sudo prlimit), and each step lowers its own
# subshell's with ulimit where the chapter meets a lower one.
sudo prlimit --nofile="$BOX_NOFILE:$BOX_NOFILE" --pid $$
# undo at the end, whatever happens: the VM gets back chapter 0's limits.
restore() { sudo $LIMITS undo >/dev/null 2>&1 || true; }
trap 'cleanup; restore' EXIT
trap 'cleanup; restore; exit 1' INT TERM

# The kernel's view: free memory, slab, TCP's sockets and buffer pages.
meminfo() { awk -v k="$1" '$1 == k":" {print $2}' /proc/meminfo; }
snap() {
  echo "$1: MemAvailable $(meminfo MemAvailable) kB, Slab $(meminfo Slab) kB, SUnreclaim $(meminfo SUnreclaim) kB"
  echo "$1: /proc/net/sockstat $(grep '^TCP:' /proc/net/sockstat)"
  echo "$1: ss -s $(ss -s | grep '^TCP:')"
  echo "$1: connections the firewall tracks: $(cat /proc/sys/net/netfilter/nf_conntrack_count 2>/dev/null || echo none)"
}
# Sockets in use by TCP, from sockstat (both ends of each connection
# count), IPv4 and IPv6: Java's servers accept on IPv6 sockets, even for a
# call to 127.0.0.1.
inuse() { awk '/^TCP6?:/ {n += $3} END {print n}' /proc/net/sockstat /proc/net/sockstat6; }
# settle [TENTHS] [N]: until N lines are up (both ends of each counted), or
# TCP's sockets stop growing for 2 s (10 s with N), at most TENTHS tenths.
settle() {
  last=-1 same=0 i=0 want=${2:-0} still=4
  [ "$want" -gt 0 ] && still=20
  while [ $same -lt $still ] && [ $i -lt "${1:-1200}" ]; do
    [ "$want" -gt 0 ] && [ $(( $(inuse) / 2 )) -ge "$want" ] && break
    now=$(inuse)
    if [ "$now" = "$last" ]; then same=$((same + 1)); else same=0; fi
    last=$now
    sleep 0.5; i=$((i + 5))
  done
}
# room: until no line of an earlier run is still open on a server port (at
# most 3 minutes; lines the kernel keeps for a while after they close do
# not count: the servers reuse the port anyway).
room() {
  i=0
  while [ $i -lt 180 ]; do
    left=$(ss -Htan "( src 127.0.0.1 and sport >= :$PORT and sport < :$((PORT + 200)) )" | grep -v -c -e '^LISTEN' -e '^TIME-WAIT' || true)
    [ "$left" -eq 0 ] && break
    sleep 1; i=$((i + 1))
  done
  sleep 2
}
# watchdog: stops the load tool if free memory falls under 1 GiB, or after
# CAP seconds; writes what it did to $SCRATCH/watchdog.
watchdog() {
  : >"$SCRATCH/watchdog"
  cap=${1:-600}
  (
    t=0 low=999999999
    while [ $t -lt $((cap * 10)) ]; do
      a=$(meminfo MemAvailable)
      [ "$a" -lt "$low" ] && low=$a && echo "lowest MemAvailable $low kB" >"$SCRATCH/watchdog.low"
      if [ "$a" -lt 1048576 ]; then
        echo "watchdog: MemAvailable $a kB, under 1 GiB, at $(( $(inuse) / 2 )) connections: the load tool stopped" >>"$SCRATCH/watchdog"
        pkill -f "$SCRATCH/mela load" || true; pkill -f "$SCRATCH/mela fanout" || true
        exit 0
      fi
      sleep 0.1; t=$((t + 1))
    done
    echo "watchdog: $cap s passed, at $(( $(inuse) / 2 )) connections: the load tool stopped" >>"$SCRATCH/watchdog"
    pkill -f "$SCRATCH/mela load" || true
  ) &
  DOG=$!
}
stop_dog() { kill "$DOG" 2>/dev/null || true; wait "$DOG" 2>/dev/null || true; }
# server LOG CMD...: in the background, its output in $SCRATCH/LOG; SPID
# is the process that listens on $PORT (java, erl and the venv's python
# start under another name).
server() {
  log=$SCRATCH/$1
  shift
  : >"$log"
  "$@" >"$log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  i=0
  until ss -Htln "( sport = :$PORT )" | grep -q .; do
    i=$((i + 1))
    [ $i -le 600 ] || { echo "$CH: $1 did not start" >&2; cat "$log" >&2; exit 1; }
    sleep 0.1
  done
  sleep 1
  SPID=$(ss -Htlnp "( sport = :$PORT )" | sed -n 's/.*pid=\([0-9]*\).*/\1/p' | head -n 1)
  [ -n "$SPID" ] || SPID=$SERVER
}
stop_server() {
  kill "$SPID" 2>/dev/null || true
  kill "$SERVER" 2>/dev/null || true
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
}
rss() { awk '/^VmRSS/ {print $2}' "/proc/$1/status" 2>/dev/null || echo 0; }
hwm() { awk '/^VmHWM/ {print $2}' "/proc/$1/status" 2>/dev/null || echo 0; }
nthreads() { ls "/proc/$1/task" 2>/dev/null | wc -l | tr -d ' '; }
load() { "$MELA" load --echo --port "$PORT" "$@"; }

if want version; then
  { header "mela --version; uname -r; nproc; the runtimes' versions"
    "$MELA" --version; uname -r; nproc
    echo "rustc: $(rustc --version)"
    echo "go: $(go version | cut -d ' ' -f 3)"
    echo "node: $(node --version) (libuv $(node -p process.versions.uv))"
    echo "python3: $(python3 --version | cut -d ' ' -f 2); uvloop $("$UVLOOP_VENV/bin/python" -c 'import uvloop; print(uvloop.__version__)' 2>/dev/null || echo none)"
    echo "java: $(java -version 2>&1 | head -n 1)"
    echo "erlang: $(erl -noshell -eval 'io:format("OTP ~s, erts ~s~n", [erlang:system_info(otp_release), erlang:system_info(version)]), halt().')"
    echo "netty: $(ls "$NETTY_DIR/$NETTY" | grep -c jar) jars of $NETTY"
    echo "systemd: $(systemctl --version | head -n 1)"
  } >"$RAW/$PRE-version.txt"
fi
want test && { header "cargo test -q --lib (limits, sys::limits) (in code/)"
  nice -n 19 cargo test -j 2 --release --lib -- limits:: 2>/dev/null |
    grep -E '^test (limits::|sys::limits::|result)'
} >"$RAW/$PRE-test.txt"

# --- 16.1: Ubuntu's own limits, as a new login has them ---
if want limits || want walk; then
  sudo $LIMITS ubuntu >/dev/null
fi
want limits && { header "sudo sh code/lab/million-limits.sh ubuntu; then, in a shell with Ubuntu's open-file limits (ulimit -Sn 1024; ulimit -Hn 524288): mela limits; systemctl show -p DefaultLimitNOFILESoft -p DefaultLimitNOFILE"
  (ulimit -Sn 1024 && ulimit -Hn 524288 && "$MELA" limits)
  systemctl show -p DefaultLimitNOFILESoft -p DefaultLimitNOFILE
} >"$RAW/$PRE-limits.txt"

# --- 16.2 to 16.4: Chetan pushes up, and meets each limit in turn (one
# run each; the walk starts from Ubuntu's values) ---
walk() {
  want walk || return 0
  sudo $LIMITS ubuntu >/dev/null
  # Open files: the tool, then the server, at a new login's 1,024.
  { header "ulimit -Sn 1024 (Ubuntu's, both terminals); mela echo --epoll --port $PORT; mela load --echo --port $PORT --phones 2000 --threads 4; then the tool's terminal at ulimit -n 524288 (one run each)"
    room
    server echo.log sh -c "ulimit -Sn 1024 && ulimit -Hn 524288 && exec $MELA echo --epoll --port $PORT"
    echo "== the tool at 1024"
    (ulimit -Sn 1024 && ulimit -Hn 524288 && load --phones 2000 --threads 4 --quiet 1 --watch "$SPID")
    stop_server; room
    server echo.log sh -c "ulimit -Sn 1024 && ulimit -Hn 524288 && exec $MELA echo --epoll --port $PORT"
    echo "== the tool at 524288, the server still at 1024"
    (ulimit -Sn 524288 && ulimit -Hn 524288 && load --phones 2000 --threads 4 --quiet 1 --watch "$SPID")
    sleep 1
    echo "== the server said"
    grep -v 'phones on the line: 0,' "$SCRATCH/echo.log" | tail -n 2
    stop_server
  } >"$RAW/$PRE-files.txt"
  # Ports: from one address to one port; then 64 addresses.
  { header "ulimit -n 524288; mela echo --epoll --port $PORT; mela load --echo --port $PORT --phones 100000 --threads 4 [--from-ips 64] (Ubuntu's port range, 32768 60999; one run each)" timed
    room
    server echo.log sh -c "ulimit -Sn 524288 && ulimit -Hn 524288 && exec $MELA echo --epoll --port $PORT"
    echo "== from 127.0.0.1 alone"
    (ulimit -Sn 524288 && ulimit -Hn 524288 && load --phones 100000 --threads 4 --quiet 1 --watch "$SPID")
    stop_server; room
    server echo.log sh -c "ulimit -Sn 524288 && ulimit -Hn 524288 && exec $MELA echo --epoll --port $PORT"
    echo "== from 127.1.0.1 to 127.1.0.64"
    (ulimit -Sn 524288 && ulimit -Hn 524288 && load --phones 100000 --from-ips 64 --threads 4 --quiet 1 --watch "$SPID")
    stop_server
  } >"$RAW/$PRE-ports.txt"
  # Open files again, at the hard limit; then root raises it.
  { header "ulimit -n 524288 (the hard limit); mela echo --epoll --port $PORT; mela load --echo --port $PORT --phones 600000 --from-ips 64 --threads 4 (one run)" timed
    room
    server echo.log sh -c "ulimit -Sn 524288 && ulimit -Hn 524288 && exec $MELA echo --epoll --port $PORT"
    (ulimit -Sn 524288 && ulimit -Hn 524288 && load --phones 600000 --from-ips 64 --threads 4 --quiet 1 --watch "$SPID")
    echo "== this shell, as a user: ulimit -Hn 2100000"
    (ulimit -Sn 524288 && ulimit -Hn 524288 && ulimit -Hn 2100000) 2>&1 | sed 's/^.*ulimit/ulimit/' || true
    echo "== as root: sudo prlimit --nofile=2100000:2100000 --pid \$\$; ulimit -n"
    ulimit -n
    stop_server
  } >"$RAW/$PRE-files-hard.txt"
  # A million from 64 addresses with Ubuntu's port range: past half the
  # range, every bind searches the odd ports first (60 s, then stopped).
  { header "ulimit -n 2100000; mela echo --epoll --port $PORT; mela load --echo --port $PORT --phones $MILLION --from-ips 64 --threads 4 (Ubuntu's port range, 32768 60999; stopped after 60 s; one run); then sudo sh code/lab/million-limits.sh apply ports and the same again" timed
    room
    server echo.log "$MELA" echo --epoll --port "$PORT"
    nstat -n >/dev/null 2>&1 || true
    watchdog 60
    load --phones "$MILLION" --from-ips 64 --threads 4 --quiet 5 --watch "$SPID" >"$SCRATCH/load.txt" 2>&1 || true
    stop_dog
    cat "$SCRATCH/watchdog"
    echo "== the server's count, every 5 s"
    grep 'phones on the line' "$SCRATCH/echo.log" | awk 'NR % 5 == 0' | sed 's/, threads.*//' | head -n 13
    echo "== the tool's threads, as the run was stopped: $(grep 'phones connected' "$SCRATCH/load.txt" || echo 'no count: the tool was stopped')"
    stop_server; room
    echo "== sudo sh code/lab/million-limits.sh apply ports"
    sudo $LIMITS apply ports | grep ports
    server echo.log "$MELA" echo --epoll --port "$PORT"
    watchdog 300
    load --phones "$MILLION" --from-ips 64 --threads 4 --quiet 5 --watch "$SPID"
    stop_dog; cat "$SCRATCH/watchdog"
    stop_server
  } >"$RAW/$PRE-ports-half.txt"
}

# --- 16.5: the listen backlog, when every phone calls at once (--pace 0) ---
queue() {
  want queue || return 0
  sudo $LIMITS apply ports >/dev/null
  sudo sysctl -q -w net.core.somaxconn=4096 net.ipv4.tcp_max_syn_backlog=1024
  { header "mela echo --epoll --port $PORT [--backlog 65535]; mela load --echo --port $PORT --phones $MILLION --from-ips 64 --threads 4 --pace 0 (every phone calls at once: no limit on the calls waiting); Rust's own listen queue of 128 (one run, stopped after 180 s), then --backlog 65535 with somaxconn 4096 and with 65535 ($RUNS runs each)" timed
    for way in rust asked raised; do
      [ $way = raised ] && { echo "== sudo sh code/lab/million-limits.sh apply queue"; sudo $LIMITS apply queue | grep somaxconn; }
      extra= runs=$RUNS cap=300
      [ $way != rust ] && extra="--backlog 65535"
      [ $way = rust ] && runs=1 cap=180
      : >"$SCRATCH/secs"; : >"$SCRATCH/drops"
      for r in $(seq 1 "$runs"); do
        room
        server echo.log "$MELA" echo --epoll --port "$PORT" $extra
        q=$(ss -Htln "( sport = :$PORT )" | awk '{print $3}')
        nstat -n >/dev/null 2>&1 || true
        watchdog $cap
        load --phones "$MILLION" --from-ips 64 --threads 4 --pace 0 --quiet 1 >"$SCRATCH/load.txt" 2>&1 || true
        stop_dog
        drops=$(nstat -z TcpExtListenOverflows | awk '/ListenOverflows/ {print $2}')
        secs=$(sed -n 's/.*all in \([0-9.]*\) s.*/\1/p' "$SCRATCH/load.txt")
        if [ -n "$secs" ]; then
          echo "$way, run $r: the listen queue (ss -ltn Send-Q) $q; $(grep 'phones connected' "$SCRATCH/load.txt" | sed 's/Chetan.s count: //'); calls dropped because the queue was full (nstat TcpExtListenOverflows): $drops"
          echo "$secs" >>"$SCRATCH/secs"; echo "$drops" >>"$SCRATCH/drops"
        else
          echo "$way, run $r: the listen queue (ss -ltn Send-Q) $q; $(cat "$SCRATCH/watchdog"); calls dropped because the queue was full (nstat TcpExtListenOverflows): $drops"
        fi
        stop_server
      done
      if [ "$runs" -gt 1 ]; then
        all_runs "$SCRATCH/secs" "$way, every phone connected in" s
        all_runs "$SCRATCH/drops" "$way, calls dropped" ""
      fi
    done
  } >"$RAW/$PRE-queue.txt"
}

# --- 16.6: the million, held. mela's chapter 4 loop (one thread,
# epoll), every phone connected 64 at a time, then 20 s quiet ---
million() {
  want million || return 0
  sudo $LIMITS apply ports queue >/dev/null
  { header "mela echo --epoll --port $PORT --backlog 65535; mela load --echo --port $PORT --phones $MILLION --from-ips 64 --threads 4 --quiet 20 --watch PID; the kernel's memory read before the first call and once every line is up ($RUNS runs)" timed
    : >"$SCRATCH/secs"; : >"$SCRATCH/kper"; : >"$SCRATCH/srv"; : >"$SCRATCH/cpu"
    for r in $(seq 1 "$RUNS"); do
      room
      server echo.log "$MELA" echo --epoll --port "$PORT" --backlog 65535
      snap "run $r, before" >"$SCRATCH/before"
      slab0=$(meminfo Slab)
      watchdog 300
      load --phones "$MILLION" --from-ips 64 --threads 4 --quiet 20 --watch "$SPID" >"$SCRATCH/load.txt" &
      L=$!
      settle
      sleep 2
      slab1=$(meminfo Slab)
      cat "$SCRATCH/before"
      snap "run $r, every line up"
      if [ "$r" = 1 ]; then
        echo "run 1, every line up: sudo slabtop -o -s c (the ten biggest caches)"
        sudo slabtop -o -s c | sed -n '7,17p'
      fi
      wait $L || true
      stop_dog
      conns=$(sed -n 's/.*count: \([0-9]*\) phones connected.*/\1/p' "$SCRATCH/load.txt")
      sed "s/^/run $r: /" "$SCRATCH/load.txt"
      echo "run $r: the server's own words: $(grep 'phones on the line' "$SCRATCH/echo.log" | tail -n 3 | head -n 1)"
      per=$(( (slab1 - slab0) * 1024 / conns ))
      echo "run $r: the kernel's slab grew by $((slab1 - slab0)) kB for $conns connections: $per bytes a connection, both ends"
      sed -n 's/.*all in \([0-9.]*\) s.*/\1/p' "$SCRATCH/load.txt" >>"$SCRATCH/secs"
      echo "$per" >>"$SCRATCH/kper"
      sed -n 's/.*KiB with [0-9]* quiet phones: \([0-9]*\) bytes a phone.*/\1/p' "$SCRATCH/load.txt" >>"$SCRATCH/srv"
      sed -n 's/.*The server, quiet: \([0-9.]*\)% of one core.*/\1/p' "$SCRATCH/load.txt" >>"$SCRATCH/cpu"
      stop_server
    done
    all_runs "$SCRATCH/secs" "every phone connected in" s
    all_runs "$SCRATCH/kper" "the kernel's slab, a connection (both ends)" bytes
    all_runs "$SCRATCH/srv" "the server's own memory, a phone" bytes
    all_runs "$SCRATCH/cpu" "the server's CPU, 20 s quiet" "% of one core"
  } >"$RAW/$PRE-million.txt"
}

# --- 16.7: every runtime at the largest count it holds (one run each) ---
build_referees() {
  (cd referees/go-echo && nice -n 19 go build -p 2 -o "$SCRATCH/go-echo" .)
  (cd referees/tokio-echo && nice -n 19 cargo build -q --release -j 2)
  cp "$CARGO_TARGET_DIR/release/tokio-echo" "$SCRATCH/tokio-echo"
  mkdir -p "$SCRATCH/java" "$SCRATCH/erlang" "$SCRATCH/netty"
  nice -n 19 javac -d "$SCRATCH/java" referees/java-echo/EchoNio.java referees/java-echo/EchoVirtual.java
  nice -n 19 erlc -o "$SCRATCH/erlang" referees/erlang-echo/echo.erl
  NETTY_CP=$(ls "$NETTY_DIR/$NETTY"/*.jar | tr '\n' ':')
  nice -n 19 javac -nowarn -Xlint:-deprecation -d "$SCRATCH/netty" -cp "$NETTY_CP" \
    referees/netty-echo/NettyEcho.java 2>/dev/null
}
runtime_cmd() {
  case $1 in
    mela) echo "$MELA echo --epoll --port $PORT --backlog 65535" ;;
    mela-4) echo "$MELA desk --loops 4 --accept hand --port $PORT" ;;
    tokio) echo "$SCRATCH/tokio-echo $PORT 1" ;;
    go) echo "$SCRATCH/go-echo $PORT 1" ;;
    node) echo "node referees/node/echo.js $PORT" ;;
    uvloop) echo "$UVLOOP_VENV/bin/python referees/python/echo.py --uvloop $PORT" ;;
    asyncio) echo "python3 referees/python/echo.py $PORT" ;;
    nio) echo "java -cp $SCRATCH/java EchoNio $PORT 1" ;;
    virtual) echo "java -cp $SCRATCH/java EchoVirtual $PORT 1" ;;
    netty) echo "java --enable-native-access=ALL-UNNAMED -cp ${NETTY_CP}$SCRATCH/netty NettyEcho epoll $PORT 1" ;;
    erlang) echo "erl +P 2000000 +Q 2000000 -noshell -pa $SCRATCH/erlang -s echo main $PORT 1" ;;
  esac
}
runtimes() {
  want runtimes || return 0
  sudo $LIMITS apply ports queue >/dev/null
  build_referees
  # asyncio and Erlang held a million for a few seconds in the first runs,
  # then the kernel stopped each for lack of memory (warstories-ch16.md):
  # they run at 700,000.
  { header "SERVER on port $PORT; mela load --echo --port $PORT --phones N --from-ips 64 --threads 4 --quiet 10 --watch PID (N a million, 700,000 for asyncio and Erlang; one run each; stopped after 10 minutes, or when the VM's free memory falls under 1 GiB)" timed
    for spec in ${RUNTIMES:-mela mela-4 tokio go node uvloop asyncio:700000 nio virtual netty erlang:700000}; do
      rt=${spec%%:*} n=$MILLION
      [ "$rt" != "$spec" ] && n=${spec#*:}
      room
      # shellcheck disable=SC2046
      sudo dmesg -C
      server rt.log $(runtime_cmd "$rt")
      slab0=$(meminfo Slab); avail0=$(meminfo MemAvailable)
      watchdog 600
      load --phones "$n" --from-ips 64 --threads 4 --quiet 10 --watch "$SPID" >"$SCRATCH/load.txt" 2>&1 &
      L=$!
      settle 6000 "$n"
      sleep 1
      slab1=$(meminfo Slab); conns=$(( ($(inuse) - 1) / 2 )); avail1=$(meminfo MemAvailable)
      wait $L || true
      stop_dog
      c=$(sed -n 's/.*count: \([0-9]*\) phones connected.*/\1/p' "$SCRATCH/load.txt")
      [ -n "$c" ] && conns=$c
      echo "== $rt: $(runtime_cmd "$rt" | sed "s|$SCRATCH|OUT|g; s|$HOME|~|g; s|${NETTY_CP:-NONE}|NETTY_JARS:|")"
      sed "s/^/$rt: /" "$SCRATCH/load.txt"
      sed "s/^/$rt: /" "$SCRATCH/watchdog"
      echo "$rt: the server, still running after the quiet part: $([ -d "/proc/$SPID" ] && echo yes || echo no); processes the kernel stopped for lack of memory during the run: $(sudo dmesg | grep -c "Killed process" || true)"
      echo "$rt: the kernel: $conns connections up; slab +$((slab1 - slab0)) kB, $(( (slab1 - slab0) * 1024 / (conns > 0 ? conns : 1) )) bytes a connection (both ends); MemAvailable $avail0 kB before, $avail1 kB with them; $(cat "$SCRATCH/watchdog.low" 2>/dev/null)"
      stop_server
    done
  } >"$RAW/$PRE-runtimes.txt"
}

# --- 16.8: Gudiya's photo to a million subscribers through chapter 10's
# broker (one loop), timed; then with tcp_mem four times as large ---
fanout() {
  want fanout || return 0
  sudo $LIMITS apply ports queue >/dev/null
  mem0=$(sysctl -n net.ipv4.tcp_mem | tr '\t' ' ')
  { header "mela broker --port $PORT; mela fanout --port $PORT --phones $MILLION --readers 4 --from-ips 64 --times 3 (one run each: tcp_mem as Ubuntu set it, $mem0; then four times as large)" timed
    for way in ubuntu four; do
      room
      if [ $way = four ]; then
        set -- $mem0
        sudo sysctl -q -w net.ipv4.tcp_mem="$(($1 * 4)) $(($2 * 4)) $(($3 * 4))"
      fi
      echo "== tcp_mem $(sysctl -n net.ipv4.tcp_mem | tr '\t' ' ') pages"
      server broker.log "$MELA" broker --port "$PORT"
      : >"$SCRATCH/tcpmem"
      ( while sleep 0.25; do awk '/^TCP:/ {print $NF}' /proc/net/sockstat; done >>"$SCRATCH/tcpmem" ) &
      MON=$!
      watchdog 600
      sudo dmesg -C 2>/dev/null || true
      t0=$(awk '{print $14 + $15}' "/proc/$SPID/stat")
      "$MELA" fanout --port "$PORT" --phones "$MILLION" --readers 4 --from-ips 64 --times 3 || true
      t1=$(awk '{print $14 + $15}' "/proc/$SPID/stat")
      stop_dog; kill $MON; wait $MON 2>/dev/null || true
      cat "$SCRATCH/watchdog"
      echo "the broker: VmHWM $(hwm "$SPID") kB (the most it held), $(nthreads "$SPID") threads; CPU $(( (t1 - t0) / $(getconf CLK_TCK) )) s during the whole run"
      echo "TCP's buffer pages (sockstat mem), the most seen: $(sort -n "$SCRATCH/tcpmem" | tail -n 1)"
      echo "the kernel's messages (dmesg): $(sudo dmesg | grep -c -i tcp) about TCP"
      sudo dmesg | grep -i tcp | head -n 3 || true
      stop_server
    done
    sudo sysctl -q -w net.ipv4.tcp_mem="$mem0"
  } >"$RAW/$PRE-fanout.txt"
}

# --- 16.10 to 16.12: chapter 15's sharded store with a million lines ---
db() {
  want db || return 0
  sudo $LIMITS apply ports queue >/dev/null
  { header "taskset -c 0-3 mela db --port $PORT --shards 4 --dir DIR; taskset -c 4-7 mela load --db --port $PORT --phones $MILLION --from-ips 64 --threads 4 then --every 30000 --for 30, --every 10000 --for 30, --every 1000 --for 20 (one run each: each takes more than a minute), --busy $MILLION --for 60 --warm 30 ($RUNS runs)" timed
    : >"$SCRATCH/brate"; : >"$SCRATCH/bavg"; : >"$SCRATCH/bin"
    for spec in "every 30000 30 1" "every 10000 30 1" "every 1000 20 1" "busy $MILLION 60 $RUNS"; do
      set -- $spec
      for r in $(seq 1 "$4"); do
      room
      DATA=$SCRATCH/data-db
      rm -rf "$DATA"
      server db.log taskset -c 0-3 "$MELA" db --port "$PORT" --shards 4 --dir "$DATA"
      warm=
      [ "$1" = busy ] && warm="--warm 30"
      watchdog 600
      taskset -c 4-7 "$MELA" load --db --port "$PORT" --phones "$MILLION" --from-ips 64 --threads 4 --"$1" "$2" --for "$3" $warm >"$SCRATCH/load.txt" 2>&1 || true
      stop_dog
      echo "== --$1 $2 --for $3 $warm (run $r)"
      cat "$SCRATCH/load.txt" "$SCRATCH/watchdog"
      if [ "$1" = busy ]; then
        w=$(sed -n 's/.*to second [0-9]*: [0-9]* answered (\([0-9.]*\) a second); each answered in: average \([0-9.]*\) ms.*/\1 \2/p' "$SCRATCH/load.txt")
        set -- $spec
        if [ -n "$w" ]; then
          echo "$w" | awk '{printf "Little: in flight = rate x average time = %s a second x %s s = %.0f\n", $1, $2 / 1000, $1 * $2 / 1000}'
          echo "$w" | awk '{print $1}' >>"$SCRATCH/brate"
          echo "$w" | awk '{print $2 / 1000}' >>"$SCRATCH/bavg"
          echo "$w" | awk '{printf "%.0f\n", $1 * $2 / 1000}' >>"$SCRATCH/bin"
        fi
      fi
      echo "the server: VmHWM $(hwm "$SPID") kB (the most it held)"
      # Each loop's CPU, the median of the seconds in which the loops
      # answered more than 1,000 queries between them.
      grep 'loops: on the line' "$SCRATCH/db.log" | awk '{
        a = $0; sub(/.*answers \[/, "", a); sub(/\].*/, "", a)
        c = $0; sub(/.*CPU \[/, "", c); sub(/\].*/, "", c); gsub(/%/, "", c)
        n = split(a, av, " "); s = 0; for (i = 1; i <= n; i++) s += av[i]
        if (s - last > 1000) { m = split(c, cv, " "); for (i = 1; i <= m; i++) print i - 1, cv[i] }
        last = s }' >"$SCRATCH/cpus"
      for k in 0 1 2 3; do
        awk -v k=$k '$1 == k {print $2}' "$SCRATCH/cpus" >"$SCRATCH/v"
        echo "loop $k: CPU, the median of its busy seconds: $(median "$SCRATCH/v" 2>/dev/null)% of a core ($(wc -l <"$SCRATCH/v" | tr -d ' ') seconds)"
      done
      for k in 0 1 2 3; do
        grep "shard $k: phones on the line: [1-9][0-9]*, queries: [1-9]" "$SCRATCH/db.log" | grep -v ' (0 a second)' |
          sed -n 's/.*(\([0-9.]*\) writes a sync).*/\1/p' >"$SCRATCH/v"
        echo "shard $k: writes a sync, the median of its seconds with queries: $(median "$SCRATCH/v" 2>/dev/null)"
      done
      stop_server
      du -sh "$DATA" | sed "s|$SCRATCH|OUT|"
      rm -rf "$DATA"
      done
    done
    all_runs "$SCRATCH/brate" "busy, from second 30, answered a second" ""
    all_runs "$SCRATCH/bavg" "busy, from second 30, the average wait" s
    all_runs "$SCRATCH/bin" "busy, from second 30, rate x average wait" ""
  } >"$RAW/$PRE-db.txt"
}

walk
queue
million
runtimes
fanout
db
if want limits; then
  sudo $LIMITS undo >/dev/null
  { header "sudo sh code/lab/million-limits.sh apply; mela limits; then sudo sh code/lab/million-limits.sh undo"
    sudo $LIMITS apply
    "$MELA" limits
    sudo $LIMITS undo
  } >>"$RAW/$PRE-limits.txt"
fi
restore

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.16\.0$' "$RAW/$PRE-version.txt"
  grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
  grep -q 'soft 1024, hard 524288' "$RAW/$PRE-limits.txt"
  grep -q '32768 60999 (28232 ports)' "$RAW/$PRE-limits.txt"
  grep -q 'Too many open files (os error 24)' "$RAW/$PRE-files.txt"
  grep -q '^mela: error: Too many open files (os error 24)' "$RAW/$PRE-files.txt"
  # One address to one port: Ubuntu's range holds 28,232 ports.
  grep -q '28232 phones connected' "$RAW/$PRE-ports.txt"
  grep -q 'Cannot assign requested address (os error 99)' "$RAW/$PRE-ports.txt"
  grep -q '100000 phones connected, 0 refused' "$RAW/$PRE-ports.txt"
  grep -q "1000000 phones connected, 0 refused" "$RAW/$PRE-million.txt"
fi
for f in "$RAW/$PRE"-*.txt; do
  if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
    echo "$CH: $f names the home folder, the login or the host" >&2
    exit 1
  fi
done
cleanup
if busy; then echo "$CH: a server is still listening" >&2; exit 1; fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
