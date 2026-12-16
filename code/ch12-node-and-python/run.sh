#!/bin/sh
# Chapter 12, "Node and Python": reruns every run the chapter quotes, each
# into results/raw/ch12-NAME.txt (the lab VM's into results/raw/ch12-vm-NAME.txt),
# and checks the facts that do not change from machine to machine. For the
# author and the verifiers; a reader's commands are in README.md.
#   sh code/ch12-node-and-python/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=side)
#   sh code/ch12-node-and-python/run.sh mac    the Mac only
#   sh code/ch12-node-and-python/run.sh vm     inside the lab VM (the Mac part
#                                              runs it there with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds mela niced with 2 jobs; starts
# each echo server (mela desk, Node, asyncio, uvloop) on 127.0.0.1 (the Mac:
# port 2300; the VM: 10000), one at a time, and stops it, even when a step
# fails (the trap). Needs node and python3 on the Mac; uvloop goes into a
# scratch venv under code/lab/out/ch12 (with uv when it is there, else
# python3 -m venv), deleted at the end; nothing is installed globally. In
# the VM, node and the uvloop venv come from the lab script's node and
# uvloop parts. The Mac's runs with 10,000 phones each leave 10,000 of its
# ports waiting for 30 s (chapter 4); the script rests before it needs them
# again. About 25 minutes on the Mac and 20 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch12
SLUG=ch12-node-and-python
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-5}
ONLY=${ONLY:-}
UVLOOP=${UVLOOP:-0.24.0}
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PORT=$PORT_ECHO PRE=$CH ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT PRE=$CH-vm ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }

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
  for p in $PIDS; do kill "$p" 2>/dev/null || true; done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  [ $OS = vm ] || rm -rf "$SCRATCH/venv"
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
if [ $OS = mac ]; then ulimit -n 30000; else ulimit -n 250000; fi
MELA=$CARGO_TARGET_DIR/release/mela
command -v node >/dev/null || { echo "$CH: no node (the VM: linux-box.sh setup node)" >&2; exit 1; }
if [ $OS = mac ]; then
  VENV=$SCRATCH/venv
  if [ ! -x "$VENV/bin/python" ]; then
    if command -v uv >/dev/null; then
      uv venv -q -p "$(command -v python3)" "$VENV"
      uv pip install -q -p "$VENV/bin/python" "uvloop==$UVLOOP"
    else
      python3 -m venv "$VENV"
      "$VENV/bin/pip" install -q --disable-pip-version-check "uvloop==$UVLOOP"
    fi
  fi
else
  VENV=${UVLOOP_VENV:-$HOME/venv-uvloop}
  [ -x "$VENV/bin/python" ] || { echo "$CH: no uvloop venv (linux-box.sh setup uvloop)" >&2; exit 1; }
fi
machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GiB"
  else
    echo "the lab VM: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs, $(free -g | awk '/^Mem/ {print $2}') GiB"
  fi
}
runtimes() {
  echo "Node.js $(node --version) (libuv $(node -p process.versions.uv)), $(python3 --version), uvloop $("$VENV/bin/python" -c 'import uvloop; print(uvloop.__version__)') on $("$VENV/bin/python" --version)"
}
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  echo "# $(runtimes)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
tidy() { sed -e "s|$CODE/|code/|g" -e "s|$SCRATCH/|code/lab/out/ch12/|g" -e "s|$HOME/|~/|g"; }

# start NAME: one echo server in the background on $PORT, its pid in SERVER.
start() {
  case $1 in
    mela) "$MELA" desk --port "$PORT" >"$SCRATCH/server.log" 2>&1 & ;;
    node) node referees/node/echo.js "$PORT" >"$SCRATCH/server.log" 2>&1 & ;;
    asyncio) python3 referees/python/echo.py "$PORT" >"$SCRATCH/server.log" 2>&1 & ;;
    uvloop) "$VENV/bin/python" referees/python/echo.py "$PORT" --uvloop >"$SCRATCH/server.log" 2>&1 & ;;
    block) node "$HERE/block.js" "$PORT" >"$SCRATCH/server.log" 2>&1 & ;;
    block64) UV_THREADPOOL_SIZE=64 node "$HERE/block.js" "$PORT" >"$SCRATCH/server.log" 2>&1 & ;;
  esac
  SERVER=$!
  PIDS="$PIDS $SERVER"
  i=0
  until listening "$PORT"; do
    i=$((i + 1))
    [ $i -le 300 ] || { echo "$CH: $1 did not start" >&2; cat "$SCRATCH/server.log" >&2; exit 1; }
    sleep 0.1
  done
  sleep 1
}
stop_server() {
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
# room N: before N new connections on the Mac, wait until the ports for a
# phone's own end have room (each waits 30 s after its call, chapter 4). In
# the VM, wait until no line of an earlier run holds the server's port.
room() {
  if [ $OS = vm ]; then
    i=0
    while ss -Htan "( sport = :$PORT )" | grep -v '^LISTEN' | grep -q . && [ $i -lt 90 ]; do
      sleep 1; i=$((i + 1))
    done
    return 0
  fi
  # Count the Mac's ports for a phone's end in use right now (by any
  # program, so another run on the same Mac counts too), and wait until
  # N more fit in 15,000 of its 16,384, for at most 5 minutes.
  i=0
  while [ $(($(netstat -an -p tcp | awk '{n = split($4, a, "."); if (a[n] + 0 >= 49152) c++} END {print c + 0}') + $1)) -gt 15000 ] && [ $i -lt 60 ]; do
    sleep 5; i=$((i + 1))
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
# A field from the load tool's report: field FILE PATTERN SED-EXPRESSION.
field() { grep -e "$2" "$1" | head -n 1 | sed -n "$3"; }

# --- 12.1: Node's loop in phases ---
phases_run() {
  want phases || return 0
  { header "node code/$SLUG/phases.js"
    node "$HERE/phases.js"
  } >"$RAW/$PRE-phases.txt"
}

# --- 12.2: the back room: 8 hashes, a file read, a name lookup and two
# pings, with pools of 4, 8 and 10 ---
pool_run() {
  want pool || return 0
  { header "node code/$SLUG/pool.js; UV_THREADPOOL_SIZE=8 node ...; UV_THREADPOOL_SIZE=10 node ..." timed
    echo "# one run each"
    (cd "$HERE" && node pool.js)
    echo
    (cd "$HERE" && UV_THREADPOOL_SIZE=8 node pool.js)
    echo
    (cd "$HERE" && UV_THREADPOOL_SIZE=10 node pool.js)
  } >"$RAW/$PRE-pool.txt"
}

# --- 12.6: what holds Node's loop: a ping every 10 ms for 3 s, while
# another phone asks for a hash (on the loop), a JSON parse (on the loop)
# or the same hash in the back room, every 250 ms ---
block_runs() {
  want block || return 0
  { header "node code/$SLUG/block.js (hash64: UV_THREADPOOL_SIZE=64 node ...); mela call --framed --ping --times 300 --every 10, with mela call --framed --times 12 --every 250 KIND ($RUNS runs each)" timed
    start block
    head -n 1 "$SCRATCH/server.log"
    # The last, Karan's try: the same hash with a back room of 64 threads.
    for kind in none hash json pool hash64; do
      if [ $kind = hash64 ]; then stop_server; start block64; fi
      : >"$SCRATCH/p50"; : >"$SCRATCH/top"
      for r in $(seq 1 "$RUNS"); do
        "$MELA" call --port "$PORT" --framed --ping --times 300 --every 10 >"$SCRATCH/ping.txt" &
        P=$!
        if [ $kind != none ]; then
          sleep 0.2
          "$MELA" call --port "$PORT" --framed --times 12 --every 250 "${kind%64}" >"$SCRATCH/ask.txt"
        fi
        wait $P
        line=$(grep 'more lines' "$SCRATCH/ping.txt" | sed 's/^phone [0-9.:]*: //')
        echo "$kind, run $r: pings: $line"
        [ $kind = none ] || echo "$kind, run $r: the asking phone: $(grep 'more lines' "$SCRATCH/ask.txt" | sed 's/^phone [0-9.:]*: //')"
        echo "$line" | sed -n 's/.*median \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/p50"
        echo "$line" | sed -n 's/.*highest \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/top"
      done
      all_runs "$SCRATCH/p50" "$kind: a ping's median" ms
      all_runs "$SCRATCH/top" "$kind: the slowest ping" ms
    done
    stop_server
  } >"$RAW/$PRE-block.txt"
}

# --- 12.7: side by side: N phones on the line, quiet for 3 s, then each
# one message every EVERY ms for 10 s, then a tenth of them sending again
# as soon as answered for 10 s; the server's memory and CPU read between ---
side_runs() {
  want side || return 0
  if [ $OS = mac ]; then
    phones=10000 every=1000 busyn=1000 from=
  else
    phones=100000 every=10000 busyn=10000 from="--from-ips $BOX_SOURCE_IPS"
  fi
  { header "SERVER on port $PORT; mela load --echo --port $PORT --phones $phones $from --every $every --busy $busyn --for 10 --threads 4 --watch PID ($RUNS runs each)" timed
    for who in mela node asyncio uvloop; do
      for m in conn kib steady_cpu steady_p50 busy_rate busy_p50 busy_cpu threads; do : >"$SCRATCH/$m"; done
      for r in $(seq 1 "$RUNS"); do
        room "$phones"
        start $who
        "$MELA" load --echo --port "$PORT" --phones "$phones" $from --every "$every" \
          --busy "$busyn" --for 10 --threads 4 --watch "$SERVER" >"$SCRATCH/load.txt"
        stop_server
        sed "s/^/$who, run $r: /" "$SCRATCH/load.txt"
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
      all_runs "$SCRATCH/conn" "$who: all $phones connected and answered once, in" s
      all_runs "$SCRATCH/kib" "$who: the server's own memory a quiet phone" bytes
      all_runs "$SCRATCH/threads" "$who: the server's threads" ""
      all_runs "$SCRATCH/steady_cpu" "$who: steady, $phones messages every $every ms, the server's CPU" "% of one core"
      all_runs "$SCRATCH/steady_p50" "$who: steady, each back in, median" ms
      all_runs "$SCRATCH/busy_rate" "$who: busy, $busyn phones, messages a second" "a second"
      all_runs "$SCRATCH/busy_p50" "$who: busy, each back in, median" ms
      all_runs "$SCRATCH/busy_cpu" "$who: busy, the server's CPU" "% of one core"
    done
  } >"$RAW/$PRE-side.txt"
}

# --- 12.4: the Mac's kqueue in each runtime's stack: `sample` (no sudo)
# while 100 phones send a message a second ---
sample_run() {
  want sample || return 0
  { header "SERVER; mela load --echo --phones 100 --every 1000 --for 4; sample PID 2"
    for who in mela node asyncio uvloop; do
      start $who
      "$MELA" load --echo --port "$PORT" --phones 100 --every 1000 --for 4 --quiet 0 >/dev/null &
      L=$!
      sleep 1.5
      sample "$SERVER" 2 -file "$SCRATCH/sample.txt" >/dev/null 2>&1 || true
      wait $L
      stop_server
      looks=$(sed -n '/^Call graph:/{n;p;}' "$SCRATCH/sample.txt" | awk '{print $1}')
      inside=$(awk '/com.apple.main-thread/ {m = 1; next} m && / Thread_[0-9]+/ {m = 0} m && / kevent/ {for (i = 1; i <= NF; i++) if ($i ~ /^kevent/ && $(i - 1) ~ /^[0-9]+$/ && $(i - 1) + 0 > k) k = $(i - 1) + 0} END {print k + 0}' "$SCRATCH/sample.txt")
      names=$(grep -E '^ +[0-9]+ Thread_[0-9]+' "$SCRATCH/sample.txt" | sed -E 's/^ +[0-9]+ Thread_[0-9]+:? *//; s/DispatchQueue_1: com.apple.main-thread.*/main thread/; s/^$/(no name)/' | sort | uniq -c | awk '{n = $1; $1 = ""; printf "%s%s x%s", sep, substr($0, 2), n; sep = ", "}')
      echo "$who: the main thread looked at $looks times; inside kevent $inside times; threads: $names"
    done
  } >"$RAW/$PRE-sample.txt"
}

# --- 12.3 and 12.5: one message in slow motion, under strace (the VM) ---
# trace NAME: the server under strace -f -tt, one phone with one message;
# the lines from the accept to the close.
trace_one() {
  : >"$SCRATCH/strace.txt"
  case $1 in
    node) strace -f -tt -o "$SCRATCH/strace.txt" node referees/node/echo.js "$PORT" >/dev/null 2>&1 & ;;
    asyncio) strace -f -tt -o "$SCRATCH/strace.txt" python3 referees/python/echo.py "$PORT" >/dev/null 2>&1 & ;;
    uvloop) strace -f -tt -o "$SCRATCH/strace.txt" "$VENV/bin/python" referees/python/echo.py "$PORT" --uvloop >/dev/null 2>&1 & ;;
  esac
  S=$!
  PIDS="$PIDS $S"
  i=0
  until listening "$PORT"; do i=$((i + 1)); [ $i -le 300 ] || exit 1; sleep 0.1; done
  sleep 1
  "$MELA" call --port "$PORT" --framed >"$SCRATCH/call.txt"
  sleep 0.5
  pkill -P "$S" 2>/dev/null || true
  kill $(ss -Htlnp "( sport = :$PORT )" | sed -n 's/.*pid=\([0-9]*\).*/\1/p') 2>/dev/null || true
  wait "$S" 2>/dev/null || true
  PIDS=
  echo "== $1: $(grep -c ' clone3(' "$SCRATCH/strace.txt") threads started; the loop's calls from the accept to the close:"
  awk '/accept4\(.*\) = [0-9]/ {f = 1} f' "$SCRATCH/strace.txt" |
    grep -E 'accept4|epoll_|io_uring_enter|read\(|write\(|recvfrom|sendto|close\(' |
    sed -n '1,/close(/p' | sed 's/^[0-9]* //'
  echo
}
trace_runs() {
  want trace || return 0
  { header "strace -f -tt -o FILE SERVER; mela call --port $PORT --framed (one phone, one message)"
    trace_one node
    trace_one asyncio
    trace_one uvloop
  } >"$RAW/$PRE-trace.txt"
}

# One job in Node's back room under strace: the pool's threads start, a
# worker hashes, and writes 8 bytes to an eventfd that wakes the loop.
job_run() {
  want job || return 0
  { header "strace -f -tt -e trace=clone3,eventfd2,epoll_pwait,epoll_ctl,write,read -o FILE node code/$SLUG/one-job.js"
    (cd "$HERE" && strace -f -tt -e trace=clone3,eventfd2,epoll_create1,epoll_pwait,epoll_ctl,write,read -o "$SCRATCH/job.txt" node one-job.js)
    J=$SCRATCH/job.txt
    main=$(head -n 1 "$J" | cut -d ' ' -f 1)
    # The loop's own epoll and eventfd: the last pair the main thread made.
    ep=$(grep "^$main .*epoll_create1(" "$J" | tail -n 1 | sed 's/.* = //')
    ev=$(grep "^$main .*eventfd2(" "$J" | tail -n 1 | sed 's/.* = //')
    # The pool's threads: the four clone3 calls made one after another once
    # the hash is handed over (after the script itself is read).
    pool=$(awk '/One job/ {f = 1} f && / clone3\(/' "$J" | sed -n 's/.*parent_tid=\[\([0-9]*\)\].*/\1/p' | head -n 4)
    echo "== $(grep -c ' clone3(' "$J") threads started in all; the loop's epoll is $ep, its eventfd $ev; the pool's threads: $(echo $pool)"
    roles="s/^$main /loop     /"
    k=0
    for t in $pool; do k=$((k + 1)); roles="$roles; s/^$t /worker $k /"; done
    awk '/One job/ {f = 1} f' "$J" |
      grep -E " clone3\(| epoll_pwait\($ep|epoll_pwait resumed| read\($ev,| write\($ev,| write\(1," |
      grep -E "^($main|$(echo $pool | tr ' ' '|')) " |
      sed -E 's/clone3\(\{flags=[^}]*\} => \{parent_tid=\[([0-9]+)\]\}, 88\) = [0-9]+/clone3(...) = thread \1/' |
      sed "$roles" | sed -n '1,/write(1,/p'
    echo "== the loop's epoll and eventfd, made at the start:"
    grep -E "^$main .*(epoll_create1|eventfd2)\(" "$J" | sed "$roles"
  } >"$RAW/$PRE-job.txt"
}

# The calls each server makes while 5,000 phones send one message a second
# for 5 s: strace -f -c, attached with sudo (Ubuntu lets a user trace only
# the programs it starts itself, kernel.yama.ptrace_scope = 1).
calls_runs() {
  want calls || return 0
  { header "SERVER; sudo strace -f -c -p PID while mela load --echo --phones 5000 --from-ips 8 --every 1000 --for 5 --quiet 0"
    for who in mela node asyncio uvloop; do
      start $who
      sudo strace -f -c -p "$SERVER" -o "$SCRATCH/calls.txt" 2>/dev/null &
      T=$!
      sleep 1
      "$MELA" load --echo --port "$PORT" --phones 5000 --from-ips 8 --every 1000 --for 5 --quiet 0 >"$SCRATCH/load.txt"
      sudo kill -INT $T 2>/dev/null || true
      wait $T 2>/dev/null || true
      stop_server
      echo "== $who: $(grep -e 'steady, for' "$SCRATCH/load.txt" | sed 's/.*: \([0-9]* sent, [0-9]* answered\).*/\1/')"
      sed -n '1,2p' "$SCRATCH/calls.txt"
      sed -n '3,$p' "$SCRATCH/calls.txt" | grep -E ' (epoll_pwait|epoll_ctl|accept4|accept|read|write|recvfrom|sendto|io_uring_enter|futex|ioctl|setsockopt|getsockname|getpeername|close)$'
      tail -n 1 "$SCRATCH/calls.txt"
      room 5000
    done
  } >"$RAW/$PRE-calls.txt"
}

if [ $OS = mac ]; then
  want version && { header "mela --version; node --version; python3 --version; uvloop.__version__"
    "$MELA" --version; runtimes; } >"$RAW/$CH-version.txt"
  want test && { header "cargo test -q --lib (in code/)"
    nice -n 19 cargo test -q --lib -j 2 2>&1 | grep '^test result:'; } >"$RAW/$CH-test.txt"
  phases_run
  pool_run
  block_runs
  sample_run
  side_runs
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  want version && { header "mela --version; node --version; python3 --version; uvloop.__version__; strace -V"
    "$MELA" --version; runtimes; strace -V | head -n 1; } >"$RAW/$PRE-version.txt"
  phases_run
  pool_run
  trace_runs
  job_run
  calls_runs
  block_runs
  side_runs
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.12\.0$' "$RAW/$PRE-version.txt"
  grep -q 'poll:   the file read' "$RAW/$PRE-phases.txt"
  [ "$(sed -n '/^poll:/,$p' "$RAW/$PRE-phases.txt" | grep -c -e '^check:' -e '^timers:')" -eq 2 ]
  sed -n '/^check:/,$p' "$RAW/$PRE-phases.txt" | grep -q '^timers:'
  grep -q 'UV_THREADPOOL_SIZE=10' "$RAW/$PRE-pool.txt"
  [ "$(grep -c 'crypto.pbkdf2 [1-8] done' "$RAW/$PRE-pool.txt")" -eq 24 ]
  [ "$(grep -c '(no pool)' "$RAW/$PRE-pool.txt")" -eq 6 ]
  [ "$(grep -c ', 0 refused;' "$RAW/$PRE-side.txt")" -eq $((4 * RUNS)) ]
  [ "$(grep -c ' 0 wrong answers, 0 lines lost' "$RAW/$PRE-side.txt")" -eq $((4 * RUNS)) ]
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  grep -q '^test result: ok\.' "$RAW/$CH-test.txt"
  grep -q '^node: the main thread looked at [0-9]* times; inside kevent [0-9]* times' "$RAW/$CH-sample.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
if [ $OS = vm ] && [ -z "$ONLY" ]; then
  grep -q 'epoll_pwait' "$RAW/$PRE-trace.txt"
  grep -q 'EPOLL_CTL_ADD' "$RAW/$PRE-trace.txt"
  grep -q '^worker 1 .* write([0-9]*, "\\1\\0\\0\\0\\0\\0\\0\\0", 8' "$RAW/$PRE-job.txt"
  [ "$(grep -c '^== ' "$RAW/$PRE-calls.txt")" -eq 4 ]
fi
for f in "$RAW/$PRE"-*.txt; do
  if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
    echo "$CH: $f names the home folder, the login or the host" >&2
    exit 1
  fi
done
cleanup
if busy; then echo "$CH: a server is still listening" >&2; exit 1; fi

# --- the lab VM's part, from the Mac ---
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
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
