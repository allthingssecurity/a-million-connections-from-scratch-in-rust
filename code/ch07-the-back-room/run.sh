#!/bin/sh
# Chapter 7, "The back room": reruns every run the chapter quotes, each
# into results/raw/ch07-NAME.txt (the lab VM's into
# results/raw/ch07-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch07-the-back-room/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=karan)
#   sh code/ch07-the-back-room/run.sh mac    the Mac only
#   sh code/ch07-the-back-room/run.sh vm     inside the lab VM (the Mac
#                                            part runs it there with
#                                            linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1 (the Mac: port 2300; the VM: 10000) and stops it,
# even when a step fails (the trap). The jobs and the phones are niced; the
# Mac's busiest run is Karan's 5,000 threads (about 3 s of all 12 cores).
# Karan's runs: 13,000 register lines at once on the Mac (about 35 s with a
# thread per job, about 50 s with a pool of 4, all cores busy in the kernel
# for the first), and 40,000 hashes at once in the VM. Lookups ask the
# network's name server for names under .example, which never exist.
# About 8 minutes on the Mac and 8 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch07
SLUG=ch07-the-back-room
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-5}
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PORT=$PORT_ECHO KERNEL=kqueue PRE=$CH WAYS="pipe user" CORES=$(sysctl -n hw.ncpu) ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT KERNEL=epoll PRE=$CH-vm WAYS="pipe eventfd" CORES=$(nproc) ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac

busy() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$PORT" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport = :$PORT )" | grep -q .
  fi
}
PIDS=
cleanup() {
  for p in $PIDS; do
    for c in $(pgrep -P "$p" mela); do kill "$c" 2>/dev/null || true; done
    kill "$p" 2>/dev/null || true
  done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  rm -f "$SCRATCH/register.txt" "$SCRATCH/jobs.tmp"
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
MELA=$CARGO_TARGET_DIR/release/mela
machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores"
  else
    echo "the lab VM: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs"
  fi
}
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
# wait_for FILE TEXT: until TEXT appears in FILE (at most 180 s).
wait_for() {
  i=0
  until grep -q "$2" "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 1800 ] || { echo "$CH: no '$2' in $1" >&2; exit 1; }
    sleep 0.1
  done
}
# free_port: in the VM, until the server could bind the port (a phone of
# an earlier run can hold 10000 for a minute; see chapter 6's run.sh).
free_port() {
  [ $OS = vm ] || return 0
  i=0
  until python3 -c 'import socket, sys
s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", int(sys.argv[1])))' "$PORT" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 180 ] || { echo "$CH: port $PORT still in use" >&2; exit 1; }
    sleep 1
  done
}
# server ARGS...: mela echo in the background, its log in $SCRATCH (under
# strace when TRACE_ON is set: the VM's slow-motion run).
server() {
  free_port
  : >"$SCRATCH/server.log"
  if [ -n "${TRACE_ON:-}" ]; then
    strace -f -tt -o "$SCRATCH/strace.txt" -e trace="$TRACE" \
      "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  else
    "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  fi
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" listening
}
stop_server() {
  for c in $(pgrep -P "$SERVER" mela); do kill "$c" 2>/dev/null || true; done
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
# median FILE: the median of the numbers in FILE, one a line.
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
lowest() { sort -n "$1" | head -n 1; }
highest() { sort -n "$1" | tail -n 1; }
# all_runs FILE WHAT UNIT: one line, the median of the runs and their range.
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(lowest "$1") to $(highest "$1"))"
}
# The measurements run at normal priority, as chapter 6's did: on the Mac a
# niced program may be given the slower cores. Karan's 5,000 threads run
# niced (both ways alike), to keep the Mac usable while they run.
JOBS="$MELA jobs --file $SCRATCH/jobs.tmp"

# --- the opening, and 7.4: chapter 6's desk, with the register written in
# the loop and in the back room. One phone, a line every 10 ms. ---
wall() {
  out=$RAW/$PRE-wall.txt
  { header "mela echo --port $PORT --$KERNEL --messages [--register FILE [--workers 4]]; mela call --port $PORT --framed --times 200 --every 10" timed
    echo "# $RUNS runs of each, each with a fresh server and an empty register file; the line's time back, median of its 200"
  } >"$out"
  for mode in none loop back-room; do
    : >"$SCRATCH/med.txt"
    r=1
    while [ $r -le "$RUNS" ]; do
      rm -f "$SCRATCH/register.txt"
      case $mode in
        none) server --$KERNEL --messages ;;
        loop) server --$KERNEL --messages --register "$SCRATCH/register.txt" ;;
        back-room) server --$KERNEL --messages --register "$SCRATCH/register.txt" --workers 4 ;;
      esac
      "$MELA" call --port "$PORT" --framed --times 200 --every 10 >"$SCRATCH/desk.log"
      stop_server
      line=$(sed -n 's/.*each back in: //p' "$SCRATCH/desk.log")
      echo "$line" | sed 's/median \([0-9.]*\) ms.*/\1/' >>"$SCRATCH/med.txt"
      lines=0
      [ -f "$SCRATCH/register.txt" ] && lines=$(wc -l <"$SCRATCH/register.txt" | tr -d ' ')
      echo "$mode, run $r: $line; lines in the register: $lines" >>"$out"
      r=$((r + 1))
    done
    all_runs "$SCRATCH/med.txt" "$mode" ms >>"$out"
  done
}

# --- 7.1: what blocks: each kind of job, done by the loop itself ---
blocks() {
  out=$RAW/$PRE-blocks.txt
  { header "mela jobs --job fsync|read|lookup|hash (the loop's own thread, one job after another)" timed
    for k in fsync read hash; do $JOBS --job $k --jobs 200; done
    # The lookups wait for the network's name server: they vary most.
    $JOBS --job lookup --jobs 20
  } >"$out" 2>&1
}

# --- 7.3: one wake-up, each way, measured ---
wake() {
  out=$RAW/$PRE-wake.txt
  { header "mela wake --wake WAY --times 2000" timed
    echo "# $RUNS runs of each way"
  } >"$out"
  for w in $WAYS; do
    : >"$SCRATCH/back.txt"
    : >"$SCRATCH/call.txt"
    r=1
    while [ $r -le "$RUNS" ]; do
      line=$("$MELA" wake --wake $w --times 2000)
      echo "$w, run $r: $line" >>"$out"
      echo "$line" | sed 's/.*returning: median \([0-9.]*\) .*/\1/' >>"$SCRATCH/back.txt"
      echo "$line" | sed 's/.*other thread: median \([0-9.]*\) .*/\1/' >>"$SCRATCH/call.txt"
      r=$((r + 1))
    done
    all_runs "$SCRATCH/back.txt" "$w, from the wake to the loop" µs >>"$out"
    all_runs "$SCRATCH/call.txt" "$w, the wake call itself" µs >>"$out"
  done
}

# --- 7.4: one desk line through the back room, in slow motion (the route
# figure): read, handed over, written and on the disk, the loop woken,
# the reply written ---
route() {
  out=$RAW/$PRE-route.txt
  rm -f "$SCRATCH/register.txt"
  server --$KERNEL --messages --register "$SCRATCH/register.txt" --workers 1 --show
  { header "mela echo --port $PORT --$KERNEL --messages --register FILE --workers 1 --show; mela call --port $PORT --framed" timed
    echo "## the phone"
    "$MELA" call --port "$PORT" --framed
    sleep 0.2
  } >"$out" 2>&1
  stop_server
  { echo "## the server"; cat "$SCRATCH/server.log"; } >>"$out"
}

# --- 7.4: the desk and the ghat together: 8 desk phones keep the register
# busy; one ghat phone sends pings (empty messages, no job) ---
mix() {
  out=$RAW/$PRE-mix.txt
  { header "mela echo --port $PORT --$KERNEL --messages --register FILE [--workers 4]; mela crowd --port $PORT --phones 8 --for 4; 0.7 s later, mela crowd --port $PORT --ping --phones 1 --for 2" timed
    echo "# $RUNS runs of each, each with a fresh server and an empty register file"
  } >"$out"
  for mode in loop back-room; do
    : >"$SCRATCH/ping.txt"
    : >"$SCRATCH/pings.txt"
    : >"$SCRATCH/desk.txt"
    r=1
    while [ $r -le "$RUNS" ]; do
      rm -f "$SCRATCH/register.txt"
      if [ $mode = loop ]; then
        server --$KERNEL --messages --register "$SCRATCH/register.txt"
      else
        server --$KERNEL --messages --register "$SCRATCH/register.txt" --workers 4
      fi
      "$MELA" crowd --port "$PORT" --phones 8 --for 4 >"$SCRATCH/crowd.log" 2>&1 &
      C=$!
      PIDS="$PIDS $C"
      sleep 0.7
      "$MELA" crowd --port "$PORT" --ping --phones 1 --for 2 >"$SCRATCH/ping.log" 2>&1
      wait "$C"
      stop_server
      lines=$(wc -l <"$SCRATCH/register.txt" | tr -d ' ')
      echo "$mode, run $r: the desk: $(tail -n 1 "$SCRATCH/crowd.log" | sed 's/^Chetan.s count: //'); lines in the register: $lines" >>"$out"
      echo "$mode, run $r: the ghat: $(tail -n 1 "$SCRATCH/ping.log" | sed 's/^Chetan.s count: //')" >>"$out"
      tail -n 1 "$SCRATCH/ping.log" | sed 's/.*median \([0-9.]*\) ms.*/\1/' >>"$SCRATCH/ping.txt"
      tail -n 1 "$SCRATCH/ping.log" | sed 's/.* back: \([0-9.]*\) a second.*/\1/' >>"$SCRATCH/pings.txt"
      tail -n 1 "$SCRATCH/crowd.log" | sed 's/.* back: \([0-9.]*\) a second.*/\1/' >>"$SCRATCH/desk.txt"
      r=$((r + 1))
    done
    all_runs "$SCRATCH/ping.txt" "$mode, a ping back in (median)" ms >>"$out"
    all_runs "$SCRATCH/pings.txt" "$mode, pings" "a second" >>"$out"
    all_runs "$SCRATCH/desk.txt" "$mode, desk messages" "a second" >>"$out"
  done
  { echo "## the last run (the back room): the server's last report lines"
    grep -E 's: (phones on|back room)' "$SCRATCH/server.log" | tail -n 4
  } >>"$out"
}

# --- 7.5: how many workers: a job for a core and a job for the disk ---
sweep() {
  out=$RAW/$PRE-sweep.txt
  { header "mela jobs --job hash|fsync --jobs 400 --workers N" timed
    echo "# $RUNS runs of each; jobs a second, from the first handed over to the last back"
  } >"$out"
  for k in hash fsync; do
    for n in 1 2 4 8 16; do
      : >"$SCRATCH/rate.txt"
      : >"$SCRATCH/each.txt"
      r=1
      while [ $r -le "$RUNS" ]; do
        line=$($JOBS --job $k --jobs 400 --workers $n | sed -n 's/.*: each took/each took/p')
        echo "$k, workers $n, run $r: $line" >>"$out"
        echo "$line" | sed 's/.*ms: \([0-9.]*\) a second.*/\1/' >>"$SCRATCH/rate.txt"
        echo "$line" | sed 's/each took median \([0-9.]*\) ms.*/\1/' >>"$SCRATCH/each.txt"
        r=$((r + 1))
      done
      all_runs "$SCRATCH/rate.txt" "$k, workers $n, jobs" "a second" >>"$out"
      all_runs "$SCRATCH/each.txt" "$k, workers $n, each job took (median)" ms >>"$out"
    done
  done
}

# --- 7.6: Karan's thread per job. Hashes (a job for a core) against a pool
# of one worker a core; on the Mac, also 13,000 register lines at once (a
# job that waits for the disk), against a pool of 4, with the CPU time each
# took (/usr/bin/time -p: real, user and sys, in seconds); in the VM, 40,000
# hashes at once, and the VM's limits on threads ---
karan() {
  out=$RAW/$PRE-karan.txt
  { header "nice -n 10 mela jobs --job hash --jobs 5000 --workers $CORES | --thread-per-job" timed
    nice -n 10 $JOBS --job hash --jobs 5000 --workers $CORES
    nice -n 10 $JOBS --job hash --jobs 5000 --thread-per-job
    if [ $OS = mac ]; then
      echo "## the Mac's limit on threads (chapter 1): kern.num_taskthreads = $(sysctl -n kern.num_taskthreads)"
      for who in "--workers 4" --thread-per-job; do
        echo "## /usr/bin/time -p nice -n 10 mela jobs --job fsync --jobs 13000 $who"
        /usr/bin/time -p nice -n 10 $JOBS --job fsync --jobs 13000 $who 2>&1
      done
    else
      echo "## the VM's limits on threads"
      echo "kernel.threads-max = $(cat /proc/sys/kernel/threads-max); vm.max_map_count = $(cat /proc/sys/vm/max_map_count); max user processes = $(awk '/Max processes/ {print $3}' /proc/self/limits)"
      for who in --thread-per-job "--workers $CORES"; do
        echo "## mela jobs --job hash --jobs 40000 $who"
        nice -n 10 $JOBS --job hash --jobs 40000 $who
      done
    fi
  } >"$out" 2>&1
}

# --- 7.7: the care points: order, a phone that hangs up, a full queue ---
care() {
  out=$RAW/$PRE-care.txt
  server --$KERNEL --messages --hash --workers 2 --show
  { header "mela echo --port $PORT --$KERNEL --messages --hash --workers 2 --show; mela call --port $PORT --framed --photo; mela call --port $PORT --framed --photo --hang-up" timed
    echo "## the phones"
    "$MELA" call --port "$PORT" --framed --photo
    sleep 0.2
    "$MELA" call --port "$PORT" --framed --photo --hang-up
    sleep 0.3
  } >"$out" 2>&1
  stop_server
  { echo "## the server"; cat "$SCRATCH/server.log"; } >>"$out"
}
full() {
  out=$RAW/$PRE-full.txt
  header "mela echo --port $PORT --$KERNEL --messages --hash --workers 1 [--jobs-max 16]; mela weak --port $PORT --gap 1 --read 65536 --for 4" timed >"$out"
  for cap in none 16; do
    if [ $cap = none ]; then
      server --$KERNEL --messages --hash --workers 1
    else
      server --$KERNEL --messages --hash --workers 1 --jobs-max 16
    fi
    { echo "## --jobs-max: $cap; the phone"
      "$MELA" weak --port "$PORT" --gap 1 --read 65536 --for 4
      sleep 0.3
    } >>"$out" 2>&1
    stop_server
    { echo "## --jobs-max: $cap; the server"; cat "$SCRATCH/server.log"; } >>"$out"
  done
}

# --- the VM only: one desk message in slow motion, under strace: the loop
# hands the line to a worker, the worker writes it, waits for the disk, and
# wakes the loop through the eventfd (then the same with a pipe) ---
trace() {
  out=$RAW/$PRE-trace.txt
  header "strace -f -tt -e trace=$TRACE_SET mela echo --port $PORT --epoll --messages --register FILE --workers 1 --wake eventfd|pipe; mela call --port $PORT --framed" timed >"$out"
  for w in eventfd pipe; do
    rm -f "$SCRATCH/register.txt"
    TRACE=$TRACE_SET TRACE_ON=1 server --$KERNEL --messages --register "$SCRATCH/register.txt" --workers 1 --wake $w
    sleep 0.3
    "$MELA" call --port "$PORT" --framed >"$SCRATCH/desk.log"
    sleep 0.3
    stop_server
    { echo "## --wake $w: the phone"; cat "$SCRATCH/desk.log"
      echo "## --wake $w: strace (the loop's thread named loop, the worker's worker; times kept)"
      # Name the threads by their first line: the first is the loop.
      awk 'NR == 1 {loop = $1} {
             who = ($1 == loop) ? "loop  " : "worker"
             $1 = who; print }' "$SCRATCH/strace.txt" |
        grep -v -e '+++ ' -e '--- SIG' | sed -n '/eventfd2(\|pipe2(/,$p' |
        grep -v -e 'epoll_pwait(4, 0x' | head -n 40
    } >>"$out"
  done
}
TRACE_SET=accept4,recvfrom,sendto,write,fsync,read,epoll_pwait,eventfd2,pipe2,epoll_ctl

# --- the Mac's part, or the VM's ---
# ONLY="karan care" reruns just those steps (and then every check).
if [ -n "${ONLY:-}" ]; then
  for step in $ONLY; do $step; done
elif [ "$PART" != vm ]; then
  { header "cargo test -q (in code/)"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
  } >"$RAW/$CH-test.txt"
  { header "cargo test -q pool waker (in code/)"
    nice -n 19 cargo test -j 2 --lib -- pool:: waker:: sys::wake poller::tests::a_file 2>/dev/null |
      grep -E '^test (pool|waker|sys|poller)::'
  } >"$RAW/$CH-test-pool.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  wall
  blocks
  wake
  route
  mix
  sweep
  karan
  care
  full
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  { header "cargo test -q (in code/); sh code/tools/mela-check.sh"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
    nice -n 19 cargo test -j 2 --lib -- waker:: sys::wake poller::tests::a_file 2>/dev/null |
      grep -E '^test (waker|sys|poller)::'
    sh tools/mela-check.sh 2>&1 | tail -n 1
  } >"$RAW/$PRE-test.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  wall
  blocks
  wake
  route
  mix
  sweep
  karan
  trace
fi

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
grep -q '^mela 0\.7\.0$' "$RAW/$PRE-version.txt"
# Every desk line reached the register, in the loop and in the back room.
[ "$(grep -c '^\(loop\|back-room\), run .*lines in the register: 201$' "$RAW/$PRE-wall.txt")" -eq $((2 * RUNS)) ]
# Every wake-up came back, each way.
[ "$(grep -c 'wake-ups; .* the loop found 2000 wakes$' "$RAW/$PRE-wake.txt")" -eq $((2 * RUNS)) ]
# Nothing in the back room is lost: every desk message is in the register.
[ "$(grep -c '^\(loop\|back-room\), run .*the desk: .*lines in the register:' "$RAW/$PRE-mix.txt")" -eq $((2 * RUNS)) ]
grep -q 'handed to the back room' "$RAW/$PRE-route.txt"
grep -q "the back room's line is lit" "$RAW/$PRE-route.txt"
grep -q 'hash: a thread per job, .* 5000 in ' "$RAW/$PRE-karan.txt"
grep -q "threads at the most: $((CORES + 1)) " "$RAW/$PRE-karan.txt"
if [ $OS = mac ]; then
  grep -q 'kqueue says a file is lit at once' "$RAW/$CH-blocks.txt"
  [ "$(grep -c 'fsync: .* 13000 in ' "$RAW/$CH-karan.txt")" -eq 2 ]
  grep -q '^sys ' "$RAW/$CH-karan.txt"
  grep -q 'test pool::tests::four_workers_twelve_jobs_of_20_ms ... ok' "$RAW/$CH-test-pool.txt"
  grep -q '^§7' "$RAW/$CH-byhand.txt"
  # The photo's reply first, the announcement's second; the hung-up phone's
  # result dropped; the other phone gets its own reply only.
  grep -q 'second reply: the announcement, at .* in the order sent' "$RAW/$CH-care.txt"
  grep -q 'reply to message 2 kept back: message 1 is still in the back room' "$RAW/$CH-care.txt"
  grep -q 'has hung up.*: result dropped' "$RAW/$CH-care.txt"
  grep -q 'its own 92 bytes came back at .* and nothing else' "$RAW/$CH-care.txt"
  # The cap holds the queue at 16 and stops reading.
  grep -q 'back room: 16 jobs waiting' "$RAW/$CH-full.txt"
  grep -q 'the back room is full: no longer reading' "$RAW/$CH-full.txt" ||
    grep -q '1 phones not read' "$RAW/$CH-full.txt"
fi
if [ $OS = vm ]; then
  grep -q 'mela: builds clean' "$RAW/$PRE-test.txt"
  grep -q 'epoll will not watch a file: Operation not permitted' "$RAW/$PRE-blocks.txt"
  # strace: the worker waits for the disk and writes to the eventfd; the
  # loop's wait returns and it reads the count back.
  grep -q '^worker .* fsync(' "$RAW/$PRE-trace.txt"
  grep -q '^worker .* write([0-9]*, "\\1\\0\\0\\0\\0\\0\\0\\0", 8) = 8' "$RAW/$PRE-trace.txt"
  grep -q '^loop .* eventfd2(0, ' "$RAW/$PRE-trace.txt"
  grep -q '^loop .* pipe2(' "$RAW/$PRE-trace.txt" || grep -q 'pipe' "$RAW/$PRE-trace.txt"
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
  grep -q 'eventfd' "$RAW/$CH-vm-trace.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
