#!/bin/sh
# Chapter 6, "The alarm clock on the desk": reruns every run the chapter
# quotes, each into results/raw/ch06-NAME.txt (the lab VM's into
# results/raw/ch06-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch06-the-alarm-clock/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1)
#   sh code/ch06-the-alarm-clock/run.sh mac    the Mac only
#   sh code/ch06-the-alarm-clock/run.sh vm     inside the lab VM (the Mac
#                                              part runs it there with
#                                              linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1 (the Mac: port 2300; the VM: 10000) and stops it,
# even when a step fails (the trap), and stays at 10,000 connections on the
# Mac. The timer measurements are one process each, niced; the sorted list
# at a million timers takes about 4 s a run. In the VM, the clock demo sets
# the VM's own clock back 120 s with sudo and forward again (never the
# Mac's). About 12 minutes on the Mac and 4 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch06
SLUG=ch06-the-alarm-clock
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-5}
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PORT=$PORT_ECHO KERNEL=kqueue PRE=$CH ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT KERNEL=epoll PRE=$CH-vm ;;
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
CLOCK_MOVED=0
cleanup() {
  for p in $PIDS; do
    for c in $(pgrep -P "$p" mela); do kill -CONT "$c" 2>/dev/null || true; kill "$c" 2>/dev/null || true; done
    kill -CONT "$p" 2>/dev/null || true
    kill "$p" 2>/dev/null || true
  done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  # The VM's clock, if the clock demo stopped half-way: forward again.
  if [ "$CLOCK_MOVED" = 1 ]; then
    sudo date -s "@$(( $(date +%s) + 120 ))" >/dev/null
    CLOCK_MOVED=0
  fi
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
MELA=$CARGO_TARGET_DIR/release/mela
machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string)"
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
# free_port: in the VM, until the server could bind the port (the lab VM
# gives phones local ports from 1024, so a phone of an earlier run, a test's
# say, closing, can hold 10000 for a minute, and the server's bind fails).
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
  if [ -n "${TRACE_ON:-}" ]; then traced "$@"; return; fi
  free_port
  : >"$SCRATCH/server.log"
  "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" listening
}
# traced ARGS...: the same under strace (the VM only; no sudo: the server
# is strace's own child).
traced() {
  free_port
  : >"$SCRATCH/server.log"
  strace -f -tt -o "$SCRATCH/strace.txt" -e trace="$TRACE" \
    "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" listening
}
stop_server() {
  # Under strace, stop mela first: strace stops when its child does.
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
if [ $OS = mac ]; then ulimit -n 30000; else ulimit -n 250000; fi

# --- the opening: chapter 5's server keeps silent phones for ever ---
wall() {
  server --$KERNEL --messages
  "$MELA" load --port "$PORT" --framed --phones 999 --hold 20 >"$SCRATCH/load.log" 2>&1
  sleep 0.5
  stop_server
  { header "mela echo --port $PORT --$KERNEL --messages; mela load --port $PORT --framed --phones 999 --hold 20 (chapter 5's server, on mela 0.6.0)" timed
    echo "## Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the server"; cat "$SCRATCH/server.log"
  } >"$RAW/$PRE-wall.txt"
}

# --- 6.2: the nearest timer sets the wait. Two silent phones, 3 s apart,
# a 10-second quiet timer each (Karan's sorted list: exact); the loop wakes when each
# is due and at no other time. One run in slow motion, then RUNS runs for
# how late the timers fired. ---
nearest_once() {
  server --$KERNEL --messages --idle 10 --timers list --show
  "$MELA" call --port "$PORT" --framed --hold 15 >"$SCRATCH/phone-a.log" 2>&1 &
  A=$!
  sleep 3
  "$MELA" call --port "$PORT" --framed --hold 12 >"$SCRATCH/phone-b.log" 2>&1 &
  B=$!
  wait_for "$SCRATCH/server.log" "phone 2: nothing moved"
  sleep 0.3
  stop_server
  wait "$A" "$B" 2>/dev/null || true
}
nearest() {
  out=$RAW/$PRE-nearest.txt
  if [ $OS = vm ]; then
    TRACE=epoll_pwait,accept4,recvfrom,sendto
    TRACE_ON=1
  fi
  { header "mela echo --port $PORT --$KERNEL --messages --idle 10 --timers list --show; mela call --port $PORT --framed --hold 15; 3 s later, mela call --port $PORT --framed --hold 12" timed
    echo "# $RUNS runs, each with a fresh server"
  } >"$out"
  r=1
  : >"$SCRATCH/late.txt"
  while [ $r -le "$RUNS" ]; do
    nearest_once
    wakes=$(grep -c ': wake-up ' "$SCRATCH/server.log")
    empty=$(grep -c ' 0 lit$' "$SCRATCH/server.log")
    sed -n 's/.*the quiet timer fired, \([0-9.]*\) ms after it was due.*/\1/p' \
      "$SCRATCH/server.log" >>"$SCRATCH/late.txt"
    echo "run $r: $wakes wake-ups, $empty of them with nothing lit;" \
      "$(grep -c 'nothing moved for 100[0-9][0-9]\.' "$SCRATCH/server.log") phones hung up on after 10 s;" \
      "the timers fired late by $(sed -n 's/.*fired, \([0-9.]*\) ms after.*/\1/p' "$SCRATCH/server.log" | tr '\n' ' ')ms" >>"$out"
    r=$((r + 1))
  done
  { echo "all runs: the timers fired late by: median $(median "$SCRATCH/late.txt") ms, lowest $(lowest "$SCRATCH/late.txt"), highest $(highest "$SCRATCH/late.txt") ($(wc -l <"$SCRATCH/late.txt" | tr -d ' ') timers)"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"
    echo "## the last run: phone A"; cat "$SCRATCH/phone-a.log"
    echo "## the last run: phone B"; cat "$SCRATCH/phone-b.log"
    if [ $OS = vm ]; then
      echo "## the last run: strace -f -tt -e trace=$TRACE (pid scrubbed to <pid>)"
      sed 's/^[0-9]* /<pid> /' "$SCRATCH/strace.txt"
    fi
  } >>"$out"
  TRACE_ON=
}

# --- 6.3: a phone that talks keeps its line; its timer is set again
# every time bytes move. The desk talks every 2 s for 10 s, a 5-second
# quiet timer, then holds the line in silence. ---
reset() {
  server --$KERNEL --messages --idle 5 --timers list --show
  "$MELA" call --port "$PORT" --framed --times 5 --every 2000 --hold 8 >"$SCRATCH/desk.log" 2>&1
  sleep 0.3
  stop_server
  { header "mela echo --port $PORT --$KERNEL --messages --idle 5 --timers list --show; mela call --port $PORT --framed --times 5 --every 2000 --hold 8" timed
    echo "## the server"; cat "$SCRATCH/server.log"
    echo "## the desk"; cat "$SCRATCH/desk.log"
  } >"$RAW/$PRE-reset.txt"
}

# --- 6.5 to 6.8: the three structures at 10,000, 100,000 and 1,000,000
# timers, RUNS runs each, one process each ---
measure() {
  out=$RAW/$PRE-timers.txt
  { header "mela timers --timers list|heap|wheel --held N --ops 10000 (one process a run, nice -n 19)" timed
    echo "# $RUNS runs of each; per timer, in ns; the timers due at random over 60 s"
  } >"$out"
  for kind in list heap wheel; do
    for n in 10000 100000 1000000; do
      for k in add cancel fire bytes grew; do : >"$SCRATCH/m-$k.txt"; done
      r=1
      while [ $r -le "$RUNS" ]; do
        nice -n 19 "$MELA" timers --timers $kind --held $n --ops 10000 >"$SCRATCH/m.log"
        sed -n 's/.*: add [0-9]* more: \([0-9.]*\) ns each/\1/p' "$SCRATCH/m.log" >>"$SCRATCH/m-add.txt"
        sed -n 's/.*: cancel those [0-9]*: \([0-9.]*\) ns each/\1/p' "$SCRATCH/m.log" >>"$SCRATCH/m-cancel.txt"
        sed -n 's/.*ms): \([0-9.]*\) ns each.*/\1/p' "$SCRATCH/m.log" >>"$SCRATCH/m-fire.txt"
        sed -n 's/.*by its own count: [0-9]* bytes, \([0-9.]*\) bytes a timer.*/\1/p' "$SCRATCH/m.log" >>"$SCRATCH/m-bytes.txt"
        sed -n 's/.*while it was built, \([0-9.]*\) bytes a timer/\1/p' "$SCRATCH/m.log" >>"$SCRATCH/m-grew.txt"
        r=$((r + 1))
      done
      s() { echo "$(median "$SCRATCH/m-$1.txt") ($(lowest "$SCRATCH/m-$1.txt") to $(highest "$SCRATCH/m-$1.txt"))"; }
      echo "$kind, $n timers: add $(s add) ns; cancel $(s cancel) ns; fire $(s fire) ns; bytes a timer by its own count $(s bytes); resident growth a timer $(s grew)" >>"$out"
      { echo "## $kind, $n timers, the last run"; cat "$SCRATCH/m.log"; } >>"$SCRATCH/m-all.log"
    done
  done
  cat "$SCRATCH/m-all.log" >>"$out"
  rm -f "$SCRATCH/m-all.log"
}

# --- 6.9: mela 0.6.0 in slow motion: one silent phone, the wheel ---
wheel() {
  server --$KERNEL --messages --idle 10 --show
  "$MELA" call --port "$PORT" --framed --hold 12 >"$SCRATCH/phone.log" 2>&1
  stop_server
  { header "mela echo --port $PORT --$KERNEL --messages --idle 10 --show; mela call --port $PORT --framed --hold 12" timed
    echo "## the server"; cat "$SCRATCH/server.log"
    echo "## the phone"; cat "$SCRATCH/phone.log"
  } >"$RAW/$PRE-wheel.txt"
}

# --- 6.9: 9,999 silent phones, a 10-second quiet timer each, the wheel ---
idle_once() {
  server --$KERNEL --messages --idle 10
  "$MELA" load --port "$PORT" --ports 1 --framed --phones "$1" --hold 15 >"$SCRATCH/load.log" 2>&1
  sleep 1.2
  stop_server
}
idle() {
  n=$1
  out=$RAW/$PRE-idle-$((n + 1)).txt
  { header "mela echo --port $PORT --$KERNEL --messages --idle 10; mela load --port $PORT --ports 1 --framed --phones $n --hold 15" timed
    echo "# $RUNS runs, each with a fresh server"
  } >"$out"
  r=1
  while [ $r -le "$RUNS" ]; do
    idle_once "$n"
    last=$(grep 'phones hung up on, silent' "$SCRATCH/server.log" | tail -n 1)
    wakes=$(grep 'phones on the line' "$SCRATCH/server.log" | sed 's/.*a second: \([0-9]*\) wake-ups.*/\1/' | awk '{s += $1} END {print s}')
    quiet=$(grep 'phones on the line: '"$n"', ' "$SCRATCH/server.log" | sed -n 's/.*a second: \([0-9]*\) wake-ups.*/\1/p' | sed '1d' | awk '{s += $1} END {print s + 0}')
    echo "run $r: $(grep "^Chetan's count: after" "$SCRATCH/load.log");" \
      "server: ${last#*: timers: }; wake-ups in all $wakes, while every phone was on the line and silent $quiet;" \
      "resident at the most $(sed -n 's/.*resident \([0-9]*\) KiB.*/\1/p' "$SCRATCH/server.log" | sort -n | tail -n 1) KiB" >>"$out"
    r=$((r + 1))
    sleep 2
  done
  { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"
}

# --- 6.9: the phone that stops reading (chapter 5's 5.9): a cap, and a
# 5-second quiet timer ---
stopped() {
  server --$KERNEL --messages --cap 65536 --idle 5 --show
  "$MELA" weak --port "$PORT" --gap 10 --read 4096 --read-gap 20000 --for 12 >"$SCRATCH/phone.log" 2>&1 || true
  stop_server
  { header "mela echo --port $PORT --$KERNEL --messages --cap 65536 --idle 5 --show; mela weak --port $PORT --gap 10 --read 4096 --read-gap 20000 --for 12" timed
    echo "## the server (its slow-motion lines from the last photo on)"
    grep -n 'no longer reading\|quiet timer fired\|wake-up' "$SCRATCH/server.log" | tail -n 8
    echo "## the server, every line"; cat "$SCRATCH/server.log"
    echo "## the phone"; cat "$SCRATCH/phone.log"
  } >"$RAW/$PRE-stopped.txt"
}

# --- 6.10: the desk's retry timer, against a server that answers and one
# paused for 2 s (kill -STOP, then -CONT) ---
retry() {
  server --$KERNEL --messages
  "$MELA" call --port "$PORT" --framed --retry 500 >"$SCRATCH/desk-1.log" 2>&1
  kill -STOP "$SERVER"
  "$MELA" call --port "$PORT" --framed --retry 500 >"$SCRATCH/desk-2.log" 2>&1 &
  D=$!
  sleep 2
  kill -CONT "$SERVER"
  wait "$D"
  stop_server
  { header "mela echo --port $PORT --$KERNEL --messages; mela call --port $PORT --framed --retry 500; then the same with the server paused for 2 s (kill -STOP, sleep 2, kill -CONT)" timed
    echo "## the desk, the server answering"; cat "$SCRATCH/desk-1.log"
    echo "## the desk, the server paused for 2 s"; cat "$SCRATCH/desk-2.log"
  } >"$RAW/$PRE-retry.txt"
}

# --- 6.11: the wall: the desk's register on disk, from inside the loop ---
register() {
  out=$RAW/$PRE-register.txt
  { header "mela echo --port $PORT --$KERNEL --messages [--register FILE]; mela call --port $PORT --framed --times 200 --every 10" timed
    echo "# $RUNS runs of each, each with a fresh server and an empty register file; the line's time back, median of its 200"
  } >"$out"
  for mode in none register; do
    : >"$SCRATCH/med.txt"
    r=1
    while [ $r -le "$RUNS" ]; do
      rm -f "$SCRATCH/register.txt"
      if [ $mode = none ]; then server --$KERNEL --messages
      else server --$KERNEL --messages --register "$SCRATCH/register.txt"; fi
      "$MELA" call --port "$PORT" --framed --times 200 --every 10 >"$SCRATCH/desk.log"
      stop_server
      line=$(sed -n 's/.*each back in: //p' "$SCRATCH/desk.log")
      echo "$line" | sed 's/median \([0-9.]*\) ms.*/\1/' >>"$SCRATCH/med.txt"
      lines=0
      [ -f "$SCRATCH/register.txt" ] && lines=$(wc -l <"$SCRATCH/register.txt" | tr -d ' ')
      echo "$mode, run $r: $line; lines in the register: $lines" >>"$out"
      r=$((r + 1))
    done
    echo "$mode, all runs: the median of the medians $(median "$SCRATCH/med.txt") ms ($(lowest "$SCRATCH/med.txt") to $(highest "$SCRATCH/med.txt"))" >>"$out"
  done
}

# --- the VM only: the two clocks, with the VM's clock set back 120 s at
# about 3 s and forward again at about 6 s ---
clocks() {
  "$MELA" clocks --for 8 >"$SCRATCH/clocks.log" 2>&1 &
  C=$!
  PIDS="$PIDS $C"
  sleep 2.5
  sudo date -s "@$(( $(date +%s) - 120 ))" >/dev/null
  CLOCK_MOVED=1
  sleep 3
  sudo date -s "@$(( $(date +%s) + 120 ))" >/dev/null
  CLOCK_MOVED=0
  wait "$C"
  PIDS=
  { header "mela clocks --for 8; at about 2.5 s: sudo date -s @\$((\$(date +%s) - 120)); at about 5.5 s: sudo date -s @\$((\$(date +%s) + 120))" timed
    cat "$SCRATCH/clocks.log"
  } >"$RAW/$PRE-clocks.txt"
}

# --- the Mac's part, or the VM's ---
if [ "$PART" != vm ]; then
  { header "cargo test -q (in code/)"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
  } >"$RAW/$CH-test.txt"
  { header "cargo test -q timer (in code/)"
    nice -n 19 cargo test -q -j 2 --lib timer -- --test-threads 1 2>/dev/null |
      grep -E '^(running|test result)'
    nice -n 19 cargo test -j 2 --lib timer -- --test-threads 1 2>/dev/null |
      grep -E '^test timer::'
  } >"$RAW/$CH-test-timer.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  wall
  nearest
  reset
  measure
  wheel
  idle 9999
  stopped
  retry
  register
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  { header "cargo test -q (in code/); sh code/tools/mela-check.sh"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
    sh tools/mela-check.sh 2>&1 | tail -n 1
  } >"$RAW/$PRE-test.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  nearest
  idle 9999
  clocks
fi

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
grep -q '^mela 0\.6\.0$' "$RAW/$PRE-version.txt"
# The two silent phones: 6 wake-ups each run (2 accepts, 2 first lines,
# 2 timers), the 2 for the timers with nothing lit; both hung up on.
[ "$(grep -c '^run .*: [0-9]* wake-ups, 2 of them with nothing lit; 2 phones hung up on after 10 s' "$RAW/$PRE-nearest.txt")" -eq "$RUNS" ]
if [ $OS = mac ]; then
  grep -q 'the server had hung up on 0 of 999 lines' "$RAW/$CH-wall.txt"
  grep -q 'test timer::tests::a_wheel_of_8_slots ... ok' "$RAW/$CH-test-timer.txt"
  grep -q 'test timer::tests::the_wheel_cascades_one_timer_10_seconds_out ... ok' "$RAW/$CH-test-timer.txt"
  grep -q '^§6' "$RAW/$CH-byhand.txt"
  # The desk that talks is never hung up on while it talks; then is.
  [ "$(grep -c 'quiet timer set, due in 5000 ms' "$RAW/$CH-reset.txt")" -ge 6 ]
  [ "$(grep -c 'quiet timer fired' "$RAW/$CH-reset.txt")" -eq 1 ]
  # The wheel: one silent phone, two moves down a level, then it fires.
  [ "$(grep -c 'the wheel moved 1 down a level' "$RAW/$CH-wheel.txt")" -eq 2 ]
  grep -q 'quiet timer fired' "$RAW/$CH-wheel.txt"
  # Every structure and size was measured; the list's own count is 24
  # bytes a timer.
  [ "$(grep -c '^\(list\|heap\|wheel\), [0-9]* timers: add' "$RAW/$CH-timers.txt")" -eq 9 ]
  grep -q '^list, 1000000 timers: .*bytes a timer by its own count 24 ' "$RAW/$CH-timers.txt"
  # The phone that stopped reading: hung up on by its quiet timer.
  grep -q 'queue full: no longer reading' "$RAW/$CH-stopped.txt"
  grep -q 'quiet timer fired' "$RAW/$CH-stopped.txt"
  # The retry: no timer fires when the server answers; two fire when it is
  # paused for 2 s, and three copies come back.
  grep -q '1 copy sent, 1 reply back, 0 retry timers fired' "$RAW/$CH-retry.txt"
  grep -q '3 copies sent, 3 replies back, 2 retry timers fired' "$RAW/$CH-retry.txt"
  [ "$(grep -c '^register, run .*lines in the register: 201$' "$RAW/$CH-register.txt")" -eq "$RUNS" ]
fi
# Every silent phone hung up on, in every run.
[ "$(grep -c "^run .*the server had hung up on 9999 of 9999 lines" "$RAW/$PRE-idle-10000.txt")" -eq "$RUNS" ]
if [ $OS = vm ]; then
  grep -q 'mela: builds clean' "$RAW/$PRE-test.txt"
  # strace: the wait's timeout is the time to the nearest timer, and the
  # wait that ends with it returns 0.
  grep -q 'epoll_pwait(.*, 1024, [0-9][0-9]*, NULL, 8) = 0' "$RAW/$PRE-nearest.txt"
  # The time of day went back; the monotonic clock did not.
  grep -q 'by the time of day -1[0-9][0-9]\.' "$RAW/$PRE-clocks.txt"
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
  grep -q 'epoll_pwait' "$RAW/$CH-vm-nearest.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
