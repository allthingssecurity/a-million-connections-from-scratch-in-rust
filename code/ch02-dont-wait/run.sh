#!/bin/sh
# Chapter 2, "Don't wait": reruns every run the chapter quotes, each into
# results/raw/ch02-NAME.txt, and checks the facts that do not change from
# machine to machine. For the author and the verifiers; a reader's commands
# are in README.md.
#   sh code/ch02-dont-wait/run.sh
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1:2300 and stops it, even when a step fails (the trap),
# and stays at or below 10,000 connections on the Mac. About 12 minutes,
# most of it waiting for the Mac to free port numbers between the
# 10,000-phone runs.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch02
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
# fds PID: the open connections of one process with their file flags, as
# lsof +fg lists them (NB: the O_NONBLOCK flag is set).
fds() {
  lsof +fg -nP -a -p "$1" -i | awk 'NR == 1 {print "FD", "FILE-FLAG", "NAME"; next}
    {print $4, $6, $10, $11}'
}
# top_count PID: three samples of top, 2 s apart: the process's CPU share,
# its system calls so far (SYSBSD) and its CPU time. top's first CPU share
# is 0.0 and its second came out below mela's own in every run, so the
# chapter reads the counters of the second and third samples.
top_count() {
  top -l 3 -s 2 -pid "$1" -stats pid,cpu,sysbsd,time,threads 2>/dev/null |
    grep -E "^ *(PID|$1) "
}
ulimit -n 20000

{ header "cargo test -q (in code/)"
  nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
} >"$RAW/$CH-test.txt"
{ header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"

# --- 2.2: one phone; lsof shows the flag on the server's sockets ---
server --ask
"$MELA" call --port "$PORT" --hold 2 "ghat 3, is anyone there?" \
  >"$SCRATCH/phone.log" &
P1=$!
wait_for "$SCRATCH/phone.log" holding
fds "$SERVER" >"$SCRATCH/lsof.txt"
th=$(threads_of "$SERVER")
wait "$P1"
sleep 1.2
stop_server
{ header "mela echo --ask; mela call --hold 2 \"ghat 3, is anyone there?\"; lsof +fg -nP -a -p SERVER_PID -i; ps -M -p SERVER_PID"
  echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
  echo "## terminal 2: ghat 3"; cat "$SCRATCH/phone.log"
  echo "## while ghat 3 held the line: lsof +fg (FD, FILE-FLAG, NAME)"
  cat "$SCRATCH/lsof.txt"
  echo "## while ghat 3 held the line: threads $th"
} >"$RAW/$CH-one-phone.txt"

# --- 2.3: slow motion: every call the loop makes, two phones ---
server --ask --show
"$MELA" call --port "$PORT" --hold 2 "ghat 3, is anyone there?" \
  >"$SCRATCH/phone1.log" &
P1=$!
wait_for "$SCRATCH/phone1.log" holding
sleep 0.3
"$MELA" call --port "$PORT" >"$SCRATCH/phone2.log"
wait "$P1"
sleep 0.5
stop_server
{ header "mela echo --ask --show; mela call --hold 2 \"ghat 3, is anyone there?\"; mela call" timed
  echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
  echo "## terminal 2: ghat 3"; cat "$SCRATCH/phone1.log"
  echo "## terminal 3: the desk"; cat "$SCRATCH/phone2.log"
} >"$RAW/$CH-slow.txt"

# --- 2.5: nobody on the line: the loop still asks ---
server --ask
sleep 1.5
top_count "$SERVER" >"$SCRATCH/top.txt"
sleep 1
stop_server
{ header "mela echo --ask, nobody calling; top -l 3 -s 2 -pid PID -stats pid,cpu,sysbsd,time,threads" timed
  echo "## the server"; cat "$SCRATCH/server.log"
  echo "## top (SYSBSD: system calls so far; TIME: CPU time so far)"
  cat "$SCRATCH/top.txt"
} >"$RAW/$CH-idle.txt"

# held N SLEEP_MS HOLD: one run. A fresh server; Chetan's tool calls N
# phones and holds them; 2 s later the server's report line, then top and
# the desk's 100 more lines at the same time. Prints one summary line.
held() {
  n=$1 ms=$2 hold=$3
  server --ask --sleep "$ms"
  "$MELA" load --port "$PORT" --phones "$n" --hold "$hold" \
    >"$SCRATCH/load.log" 2>&1 &
  L=$!
  wait_for "$SCRATCH/load.log" holding
  sleep 2.2
  report=$(grep "phones on the line: $n," "$SCRATCH/server.log" | tail -n 1 |
    sed 's/.*resident \([0-9]*\) KiB; a second: \([0-9]*\) turns, \([0-9]*\) calls, \([0-9]*\) "not now"; CPU \([0-9.]*\)%.*/resident \1 KiB; a second: \2 turns, \3 calls, \4 not now; CPU \5%/')
  th=$(threads_of "$SERVER")
  top_count "$SERVER" >"$SCRATCH/top.txt" &
  T=$!
  "$MELA" call --port "$PORT" --times 100 >"$SCRATCH/desk.log"
  wait "$T"
  wait "$L"
  stop_server
  secs=$(sed -n 's/.*refused, in \([0-9.]*\) s/\1/p' "$SCRATCH/load.log")
  desk=$(sed -n 's/.*each back in: //p' "$SCRATCH/desk.log")
  top2=$(sed -n 6p "$SCRATCH/top.txt" | awk '{print "CPU " $2 "%, SYSBSD " $3 ", TIME " $4}')
  top1=$(sed -n 4p "$SCRATCH/top.txt" | awk '{print "SYSBSD " $3 ", TIME " $4}')
  echo "$n phones up in $secs s; threads $th; $report; the desk: $desk; top: $top1, then $top2"
}

# --- 2.4 and 2.5: one thread, 1,000 and 10,000 phones, $RUNS runs each ---
many() {
  n=$1
  out=$RAW/$CH-many-$n.txt
  { header "mela echo --ask; mela load --phones $n --hold 12; mela call --times 100; ps -M -p PID; top -l 3 -s 2 -pid PID -stats pid,cpu,sysbsd,time,threads" timed
    echo "# $RUNS runs; each with a fresh server; the report line, top and the desk while all $n lines were held"
  } >"$out"
  r=1
  while [ $r -le "$RUNS" ]; do
    echo "run $r: $(held "$n" 0 12)" >>"$out"
    r=$((r + 1))
    # A hung-up line keeps its port number busy for 30 s on macOS.
    [ "$n" -lt 5000 ] || sleep 35
  done
  { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the last run: the desk"; cat "$SCRATCH/desk.log"
    echo "## the last run: top"; cat "$SCRATCH/top.txt"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"
}
many 1000
many 10000

# --- 2.6: Karan's sleep, at 1,000 phones: 0, 1 and 10 ms ---
out=$RAW/$CH-sleep.txt
{ header "mela echo --ask --sleep MS; mela load --phones 1000 --hold 12; mela call --times 100; top -l 3 -s 2 -pid PID -stats pid,cpu,sysbsd,time,threads" timed
  echo "# $RUNS runs of each sleep; each with a fresh server; the report line, top and the desk while all 1000 lines were held"
} >"$out"
for ms in 0 1 10; do
  r=1
  while [ $r -le "$RUNS" ]; do
    echo "sleep $ms ms, run $r: $(held 1000 "$ms" 12)" >>"$out"
    r=$((r + 1))
  done
  { echo "## sleep $ms ms, the last run: the server's report lines while held"
    grep "phones on the line: 1000," "$SCRATCH/server.log" | tail -n 3
    echo "## sleep $ms ms, the last run: Chetan's tool and the desk"
    cat "$SCRATCH/load.log" "$SCRATCH/desk.log"; } >>"$out"
done

{ header "python3 code/ch02-dont-wait/byhand.py --answers ($(python3 --version))"
  python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$CH-test.txt"
grep -q '^mela 0\.2\.0$' "$RAW/$CH-version.txt"
grep -q 'the same 25 bytes came back' "$RAW/$CH-one-phone.txt"
grep -q '^3u R,W,NB' "$RAW/$CH-one-phone.txt"
grep -q '^4u R,W,NB' "$RAW/$CH-one-phone.txt"
grep -q 'threads 2$' "$RAW/$CH-one-phone.txt"
grep -q 'accept -> not now: Resource temporarily unavailable (os error 35)' "$RAW/$CH-slow.txt"
grep -q 'read phone 1 -> not now: Resource temporarily unavailable (os error 35)' "$RAW/$CH-slow.txt"
grep -q 'read phone 2 -> 88 bytes' "$RAW/$CH-slow.txt"
grep -q 'write phone 2 -> 88 bytes' "$RAW/$CH-slow.txt"
grep -q 'read phone 1 -> 0: hung up' "$RAW/$CH-slow.txt"
grep -q 'the same 88 bytes came back' "$RAW/$CH-slow.txt"
grep -q 'phones on the line: 0, threads: 2' "$RAW/$CH-idle.txt"
for n in 1000 10000; do
  [ "$(grep -c "^run .*: $n phones up in .* threads 2;" "$RAW/$CH-many-$n.txt")" -eq "$RUNS" ]
  grep -q "$n phones connected, $n replied, 0 refused" "$RAW/$CH-many-$n.txt"
done
[ "$(grep -c '^sleep .*: 1000 phones up in .* threads 2;' "$RAW/$CH-sleep.txt")" -eq $((3 * RUNS)) ]
if grep -q 'replies that did not fit' "$RAW/$CH"-*.txt; then
  echo "$CH: a reply did not fit" >&2; exit 1
fi
grep -q '^§2' "$RAW/$CH-byhand.txt"
# The desk's reply came while ghat 3 was still on the line (under 1 s).
awk '/^## terminal 3/{t=1} t && /came back at/{sub(/ ms/,""); if ($NF+0 >= 1000) exit 1}' \
  "$RAW/$CH-slow.txt"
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
