#!/bin/sh
# Chapter 3, "A lamp per line": reruns every run the chapter quotes, each
# into results/raw/ch03-NAME.txt, and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch03-a-lamp-per-line/run.sh
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1:2300 and stops it, even when a step fails (the trap),
# and stays at or below 10,000 connections on the Mac. About 25 minutes,
# most of it Chetan's 10,000 phones coming up and the Mac freeing their
# port numbers between runs. RUNS=1 makes a quick pass.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch03
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
PORT=$PORT_ECHO
RUNS=${RUNS:-5}

busy() { lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1; }
PIDS=
cleanup() {
  for p in $PIDS; do kill "$p" 2>/dev/null || true; done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a port in $PORT_FIRST-$PORT_LAST is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
MELA=$CARGO_TARGET_DIR/release/mela
machine() {
  echo "macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string)"
}
header() {
  echo "# $1"
  echo "# the Mac: $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
# wait_for FILE TEXT: until TEXT appears in FILE (at most 120 s).
wait_for() {
  i=0
  until grep -q "$2" "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 1200 ] || { echo "$CH: no '$2' in $1" >&2; exit 1; }
    sleep 0.1
  done
}
# server ARGS...: mela echo in the background, its log in $SCRATCH.
server() {
  : >"$SCRATCH/server.log"
  "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" listening
}
stop_server() {
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
threads_of() { ps -M -p "$1" | tail -n +2 | wc -l | tr -d ' '; }
rss_of() { ps -o rss= -p "$1" | tr -d ' '; }
# top_count PID: three samples of top, 2 s apart: the process's CPU share,
# its system calls so far (SYSBSD) and its CPU time. The chapter reads the
# counters of the second and third samples (top's first share is 0.0).
top_count() {
  top -l 3 -s 2 -pid "$1" -stats pid,cpu,sysbsd,time,threads 2>/dev/null |
    grep -E "^ *(PID|$1) "
}
# A hung-up line keeps its port number busy for 30 s on macOS: after a
# run with thousands of phones, wait before the next one.
cool() { [ "$1" -lt 3000 ] || sleep 35; }
ulimit -n 20000

{ header "cargo test -q (in code/)"
  nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
} >"$RAW/$CH-test.txt"
{ header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"

# --- the opening: chapter 2's loop and the poll loop, nobody calling ---
out=$RAW/$CH-idle.txt
{ header "mela echo --ask, then mela echo --poll, nobody calling, 3.5 s each; top -l 3 -s 2 -pid PID -stats pid,cpu,sysbsd,time,threads" timed
  echo "## mela echo --ask (chapter 2's loop)"
} >"$out"
server --ask
sleep 1.5
top_count "$SERVER" >"$SCRATCH/top.txt"
stop_server
{ cat "$SCRATCH/server.log"; echo "## top"; cat "$SCRATCH/top.txt"
  echo "## mela echo --poll"; } >>"$out"
server --poll
sleep 1.5
top_count "$SERVER" >"$SCRATCH/top.txt"
stop_server
{ cat "$SCRATCH/server.log"; echo "## top"; cat "$SCRATCH/top.txt"; } >>"$out"

# --- 3.4: Karan's select, 2,000 phones, then his bigger set ---
for bits in 1024 2048; do
  server --select --set-bits "$bits"
  set +e
  "$MELA" load --port "$PORT" --phones 2000 --hold 3 >"$SCRATCH/load.log" 2>&1
  set -e
  sleep 1.2
  stop_server
  name=$CH-select.txt
  [ "$bits" = 1024 ] || name=$CH-select-bigger.txt
  { header "mela echo --select --set-bits $bits; mela load --phones 2000 --hold 3"
    echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
    echo "## terminal 2: Chetan's tool"; cat "$SCRATCH/load.log"
  } >"$RAW/$name"
  sleep 35
done

# --- 3.6: one phone in slow motion: every poll call ---
server --poll --show
"$MELA" call --port "$PORT" --hold 2 "ghat 3, is anyone there?" \
  >"$SCRATCH/phone1.log" &
P1=$!
wait_for "$SCRATCH/phone1.log" holding
sleep 0.3
"$MELA" call --port "$PORT" >"$SCRATCH/phone2.log"
lsof -nP -a -p "$SERVER" -i | awk 'NR == 1 {print "FD", "NAME"; next}
  {print $4, $9, $10}' >"$SCRATCH/lsof.txt"
wait "$P1"
sleep 0.5
th=$(threads_of "$SERVER")
stop_server
{ header "mela echo --poll --show; mela call --hold 2 \"ghat 3, is anyone there?\"; mela call" timed
  echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
  echo "## terminal 2: ghat 3"; cat "$SCRATCH/phone1.log"
  echo "## terminal 3: the desk"; cat "$SCRATCH/phone2.log"
  echo "## after the desk hung up: lsof (FD, NAME)"; cat "$SCRATCH/lsof.txt"
  echo "## threads $th"
} >"$RAW/$CH-slow.txt"

# median FILE: the median of the numbers in FILE, one a line.
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) print v[(NR + 1) / 2]; else print (v[NR / 2] + v[NR / 2 + 1]) / 2 }'; }

# rate N: one run. A fresh server; Chetan's tool holds N-1 silent phones;
# 2 s later the idle report line; then the desk sends 500 lines, one every
# 10 ms (100 a second), while top counts. One summary line.
rate() {
  n=$1
  server --poll
  "$MELA" load --port "$PORT" --phones $((n - 1)) --hold 14 \
    >"$SCRATCH/load.log" 2>&1 &
  L=$!
  wait_for "$SCRATCH/load.log" holding
  sleep 2.2
  idle=$(grep "phones on the line: $((n - 1)), threads: 2; a second: 0 wake" \
    "$SCRATCH/server.log" | tail -n 1 | sed 's/.*; CPU \([0-9.]*\)%.*/\1/')
  rss=$(rss_of "$SERVER")
  th=$(threads_of "$SERVER")
  mark=$(wc -l <"$SCRATCH/server.log" | tr -d " ")
  top_count "$SERVER" >"$SCRATCH/top.txt" &
  T=$!
  "$MELA" call --port "$PORT" --times 500 --every 10 >"$SCRATCH/desk.log"
  wait "$T"
  wait "$L"
  stop_server
  # The report lines of the seconds the desk was talking (100 wake-ups or
  # so a second), and the median of each column over those seconds.
  tail -n +"$mark" "$SCRATCH/server.log" |
    grep "phones on the line: $n, threads: 2; a second: [0-9][0-9]* wake" |
    awk -F'a second: ' '{split($2, w, " "); if (w[1] >= 90) print}' \
      >"$SCRATCH/talk.txt"
  for k in wake cpu kernel mela us; do
    case $k in
      wake) sed 's/.*a second: \([0-9]*\) wake-ups.*/\1/' ;;
      cpu) sed 's/.*; CPU \([0-9.]*\)% .*/\1/' ;;
      kernel) sed 's/.*(kernel \([0-9.]*\)%.*/\1/' ;;
      mela) sed 's/.*, mela \([0-9.]*\)%).*/\1/' ;;
      us) sed 's/.*, \([0-9.]*\) µs a wake-up.*/\1/' ;;
    esac <"$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
    eval "m_$k=\$(median \"\$SCRATCH/col.txt\")"
  done
  secs=$(sed -n 's/.*refused, in \([0-9.]*\) s/\1/p' "$SCRATCH/load.log")
  desk=$(sed -n 's/.*each back in: //p' "$SCRATCH/desk.log")
  top1=$(sed -n 4p "$SCRATCH/top.txt" | awk '{print "SYSBSD " $3 ", TIME " $4}')
  top2=$(sed -n 6p "$SCRATCH/top.txt" | awk '{print "SYSBSD " $3 ", TIME " $4}')
  echo "$n phones: $((n - 1)) up in $secs s; threads $th; resident $rss KiB;" \
    "idle: CPU $idle%; talking: $m_wake wake-ups a second, CPU $m_cpu%" \
    "(kernel $m_kernel%, mela $m_mela%), $m_us µs a wake-up" \
    "($(wc -l <"$SCRATCH/talk.txt" | tr -d ' ') seconds);" \
    "the desk: $desk; top: $top1, then $top2"
}

# look N: one run. A fresh server that never waits (poll's timeout 0);
# Chetan's tool holds N silent phones; 3 s later, the last two report
# lines. One summary line.
look() {
  n=$1
  server --poll --wait 0
  "$MELA" load --port "$PORT" --phones "$n" --hold 6 >"$SCRATCH/load.log" 2>&1 &
  L=$!
  wait_for "$SCRATCH/load.log" holding
  sleep 3.3
  wait "$L"
  stop_server
  grep "phones on the line: $n, threads: 2" "$SCRATCH/server.log" |
    tail -n 3 | head -n 2 >"$SCRATCH/talk.txt"
  sed 's/.*a second: \([0-9]*\) wake-ups.*/\1/' "$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
  w=$(median "$SCRATCH/col.txt")
  sed 's/.*; CPU \([0-9.]*\)% .*/\1/' "$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
  c=$(median "$SCRATCH/col.txt")
  sed 's/.*(kernel \([0-9.]*\)%.*/\1/' "$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
  k=$(median "$SCRATCH/col.txt")
  sed 's/.*, \([0-9.]*\) µs a wake-up.*/\1/' "$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
  u=$(median "$SCRATCH/col.txt")
  echo "$n phones: $w poll calls a second, CPU $c% (kernel $k%), $u µs a call"
}

# --- 3.7 and 3.8: the cost of a wake-up at 100, 1,000 and 10,000 ---
for n in 100 1000 10000; do
  out=$RAW/$CH-rate-$n.txt
  { header "mela echo --poll; mela load --phones $((n - 1)) --hold 14; mela call --times 500 --every 10; ps -o rss= -p PID; ps -M -p PID; top -l 3 -s 2 -pid PID -stats pid,cpu,sysbsd,time,threads" timed
    echo "# $RUNS runs; each with a fresh server; $n phones on the line: Chetan's $((n - 1)) silent ones and the desk, sending a line every 10 ms"
  } >"$out"
  r=1
  while [ $r -le "$RUNS" ]; do
    echo "run $r: $(rate "$n")" >>"$out"
    r=$((r + 1))
    cool "$n"
  done
  { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the last run: the desk"; cat "$SCRATCH/desk.log"
    echo "## the last run: top"; cat "$SCRATCH/top.txt"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"

  out=$RAW/$CH-look-$n.txt
  { header "mela echo --poll --wait 0; mela load --phones $n --hold 6" timed
    echo "# $RUNS runs; each with a fresh server; poll never waits; all $n phones silent; the median of two report lines per run"
  } >"$out"
  r=1
  while [ $r -le "$RUNS" ]; do
    echo "run $r: $(look "$n")" >>"$out"
    r=$((r + 1))
    cool "$n"
  done
  { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"
done

{ header "python3 code/ch03-a-lamp-per-line/byhand.py --answers ($(python3 --version))"
  python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$CH-test.txt"
grep -q '^mela 0\.3\.0$' "$RAW/$CH-version.txt"
grep -q 'phones on the line: 0, threads: 2; a second: 0 wake-ups' "$RAW/$CH-idle.txt"
grep -q 'listening on 127.0.0.1:2300, file descriptor 3, select, a set of 1024 bits' "$RAW/$CH-select.txt"
grep -q 'is file descriptor 1024; the set has bits for 0 to 1023 (FD_SETSIZE 1024): hanging up' "$RAW/$CH-select.txt"
grep -q 'Chetan.s count: 2000 phones connected, 1020 replied' "$RAW/$CH-select.txt"
grep -q '^mela: error: select(1025): Invalid argument (os error 22)$' "$RAW/$CH-select-bigger.txt"
grep -q 'accept -> phone 2, .*file descriptor 5' "$RAW/$CH-slow.txt"
grep -q 'read and write phone 2 -> 88 bytes' "$RAW/$CH-slow.txt"
grep -q 'read phone 1 -> 0: hung up' "$RAW/$CH-slow.txt"
grep -q 'the same 88 bytes came back' "$RAW/$CH-slow.txt"
grep -q "^## threads 1$" "$RAW/$CH-slow.txt"
for n in 100 1000 10000; do
  [ "$(grep -c "^run .*: $n phones: $((n - 1)) up in .* threads 2;.* idle: CPU 0\.0[0-9]%" "$RAW/$CH-rate-$n.txt")" -eq "$RUNS" ]
  grep -q "$((n - 1)) phones connected, $((n - 1)) replied, 0 refused" "$RAW/$CH-rate-$n.txt"
  grep -q "500 more lines, each back in" "$RAW/$CH-rate-$n.txt"
  [ "$(grep -c "^run .*: $n phones: .* poll calls a second" "$RAW/$CH-look-$n.txt")" -eq "$RUNS" ]
done
if grep -q 'replies that did not fit' "$RAW/$CH"-*.txt; then
  echo "$CH: a reply did not fit" >&2; exit 1
fi
grep -q '^§3' "$RAW/$CH-byhand.txt"
# No home folder, login name or host name in a results file.
for f in "$RAW/$CH"-*.txt; do
  if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
    echo "$CH: $f names the home folder, the login or the host" >&2
    exit 1
  fi
done
cleanup
if busy; then echo "$CH: a server is still listening" >&2; exit 1; fi
echo "$CH: all runs match the book (results/raw/$CH-*.txt)"
