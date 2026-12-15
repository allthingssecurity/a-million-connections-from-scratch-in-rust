#!/bin/sh
# Chapter 1, "One caller at a time": reruns every run the chapter quotes,
# each into results/raw/ch01-NAME.txt, and checks the facts that do not
# change from machine to machine. For the author and the verifiers: the
# chapter never asks a reader to run it (the reader's commands are in
# README.md).
#   sh code/ch01-one-caller/run.sh
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1:2300 and stops it, even when a step fails (the trap),
# and stays at or below 10,000 connections and 10,000 threads on the Mac.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch01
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
# wait_for FILE TEXT: until TEXT appears in FILE (at most 60 s).
wait_for() {
  i=0
  until grep -q "$2" "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 600 ] || { echo "$CH: no '$2' in $1" >&2; exit 1; }
    sleep 0.1
  done
}
# server [--threads]: mela echo in the background, its log in $SCRATCH.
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
# 1.7: what a new Mac terminal's limit of 256 open files does to Chetan's
# tool (run alone with PART=files).
too_many() {
  server --threads
  ( ulimit -n 256; "$MELA" load --port "$PORT" --phones 1000 --hold 1 ) \
    >"$SCRATCH/load.log" 2>&1 || true
  sleep 1.2
  stop_server
  { header "ulimit -n 256; mela load --phones 1000 --hold 1 (the server started with ulimit -n 20000)" timed
    cat "$SCRATCH/load.log"; } >"$RAW/$CH-too-many.txt"
  grep -q "first error: Too many open files" "$RAW/$CH-too-many.txt"
}
# 1.4: a port that is taken: a second server on the same port (run alone
# with PART=busy).
port_busy() {
  server
  "$MELA" echo --port "$PORT" >"$SCRATCH/busy.log" 2>&1 || true
  stop_server
  { header "mela echo (terminal 1); mela echo again, while the first listens (terminal 2)"
    cat "$SCRATCH/busy.log"; } >"$RAW/$CH-port-busy.txt"
  grep -q "mela: error: 127.0.0.1:$PORT: Address already in use" "$RAW/$CH-port-busy.txt"
}
# The same open-file limit the README asks a reader to set: each of the
# server and Chetan's tool holds 10,000 connections at the largest run.
ulimit -n 20000
if [ "${PART:-all}" = files ]; then too_many; cleanup; exit 0; fi
if [ "${PART:-all}" = busy ]; then port_busy; cleanup; exit 0; fi
too_many
port_busy

{ header "cargo test -q (in code/)"
  nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
} >"$RAW/$CH-test.txt"

{ header "mela --version; sysctl kern.num_taskthreads kern.num_threads hw.memsize hw.pagesize; ulimit -n"
  "$MELA" --version
  sysctl kern.num_taskthreads kern.num_threads hw.memsize hw.pagesize
  echo "ulimit -n: $(ulimit -n)"
} >"$RAW/$CH-limits.txt"

# --- 1.3: one phone calls the echo server ---
server
"$MELA" call --port "$PORT" >"$SCRATCH/phone.log"
sleep 0.2
stop_server
{ header "mela echo (terminal 1); mela call (terminal 2)"
  echo "## terminal 1"; cat "$SCRATCH/server.log"
  echo "## terminal 2"; cat "$SCRATCH/phone.log"
} >"$RAW/$CH-one-phone.txt"

# --- 1.4: two phones with nc; the second waits for the first ---
server
( (printf 'ghat 3, is anyone there?\n'; sleep 3) | nc 127.0.0.1 "$PORT" \
  >"$SCRATCH/nc1.out" ) &
NC1=$!
wait_for "$SCRATCH/server.log" "phone 1 on the line"
printf 'the desk, testing\n' | nc 127.0.0.1 "$PORT" >"$SCRATCH/nc2.out"
wait "$NC1"
sleep 0.2
stop_server
{ header "mela echo; nc 127.0.0.1 2300 (twice, the second while the first is on the line)"
  echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
  echo "## terminal 2: nc, ghat 3 (types one line, hangs up 3 s later)"
  cat "$SCRATCH/nc1.out"
  echo "## terminal 3: nc, the desk"; cat "$SCRATCH/nc2.out"
} >"$RAW/$CH-nc.txt"

# rss_vsz PID: the resident and virtual size in KiB, as ps prints them.
rss_vsz() { ps -o rss= -o vsz= -p "$1" | awk '{print "rss " $1 " KiB, vsz " $2 " KiB"}'; }
threads_of() { ps -M -p "$1" | tail -n +2 | wc -l | tr -d ' '; }
# fds PID: the open connections of one process, as lsof lists them: the
# file descriptor and the addresses (lsof's user column is left out).
fds() {
  lsof -nP -a -p "$1" -i | awk 'NR == 1 {print "FD", "NAME"; next}
    {print $4, $9, $10}'
}
# two_phones [--threads]: phone 1 holds the line 3 s; phone 2 calls while
# it does. Halfway, lsof lists what the server and phone 2 hold.
two_phones() {
  server "$@"
  "$MELA" call --port "$PORT" --hold 3 "ghat 3, is anyone there?" \
    >"$SCRATCH/phone1.log" &
  P1=$!
  wait_for "$SCRATCH/phone1.log" holding
  "$MELA" call --port "$PORT" >"$SCRATCH/phone2.log" &
  P2=$!
  wait_for "$SCRATCH/phone2.log" "sent 88 bytes"
  if [ $# -eq 0 ]; then
    sleep 0.5
    fds "$SERVER" >"$SCRATCH/lsof-server.txt"
    fds "$P2" >"$SCRATCH/lsof-phone2.txt"
    { rss_vsz "$SERVER"; echo "threads $(threads_of "$SERVER")"; } \
      >"$SCRATCH/ps-server.txt"
  fi
  wait "$P2"
  wait "$P1"
  sleep 1.2
  stop_server
  echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
  echo "## terminal 2: ghat 3"; cat "$SCRATCH/phone1.log"
  echo "## terminal 3: the desk"; cat "$SCRATCH/phone2.log"
  if [ $# -eq 0 ]; then
    echo "## while phone 2 waited: lsof -nP -a -p SERVER_PID -i"
    cat "$SCRATCH/lsof-server.txt"
    echo "## while phone 2 waited: lsof -nP -a -p PHONE2_PID -i"
    cat "$SCRATCH/lsof-phone2.txt"
    echo "## while phone 2 waited: ps -o rss= -o vsz= -p SERVER_PID; ps -M -p SERVER_PID"
    cat "$SCRATCH/ps-server.txt"
  fi
}
{ header "mela echo; mela call --hold 3 \"ghat 3, is anyone there?\"; mela call" timed
  two_phones
} >"$RAW/$CH-second-phone.txt"

# --- 1.5: Chetan's count against one phone at a time ---
server
"$MELA" load --port "$PORT" --phones 2 >"$SCRATCH/load.log" 2>&1 || true
stop_server
{ header "mela echo; mela load --phones 2" timed
  echo "## the server"; cat "$SCRATCH/server.log"
  echo "## Chetan's tool"; cat "$SCRATCH/load.log"
} >"$RAW/$CH-count-one.txt"

# --- 1.6: Karan's fix, the same two phones ---
{ header "mela echo --threads; mela call --hold 3 \"ghat 3, is anyone there?\"; mela call" timed
  two_phones --threads
} >"$RAW/$CH-threads-two.txt"

# --- 1.7: a thread per phone at 1,000 and 10,000 phones, $RUNS runs each ---
many() {
  n=$1
  out=$RAW/$CH-threads-$n.txt
  { header "mela echo --threads; mela load --phones $n --hold 4; ps -o rss= -o vsz= -p PID; ps -M -p PID; vmmap -summary PID" timed
    echo "# $RUNS runs; each with a fresh server; memory read while all $n lines were held"
  } >"$out"
  r=1
  while [ $r -le "$RUNS" ]; do
    server --threads
    sleep 1.2
    before=$(rss_vsz "$SERVER")
    "$MELA" load --port "$PORT" --phones "$n" --hold 4 \
      >"$SCRATCH/load.log" 2>&1 &
    L=$!
    wait_for "$SCRATCH/load.log" holding
    sleep 1.5
    held=$(rss_vsz "$SERVER")
    th=$(threads_of "$SERVER")
    if [ $r -eq "$RUNS" ]; then
      vmmap -summary "$SERVER" 2>/dev/null |
        grep -E '^( +VIRTUAL|REGION TYPE|Stack|Physical footprint:)' >"$SCRATCH/vmmap.txt"
    fi
    wait "$L"
    sleep 1.2
    stop_server
    took=$(sed -n 's/.*starting the threads took \([0-9.]*\) ms.*/\1/p' \
      "$SCRATCH/server.log" | tail -n 1)
    secs=$(sed -n 's/.*refused, in \([0-9.]*\) s/\1/p' "$SCRATCH/load.log")
    echo "run $r: $n phones in $secs s; before: $before; held: $held, threads $th; starting threads took $took ms" >>"$out"
    r=$((r + 1))
    # Each hung-up line keeps its port number busy for 30 s on macOS;
    # wait it out so the next run finds 10,000 free ones.
    [ "$n" -lt 5000 ] || sleep 35
  done
  { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"
    echo "## the last run: vmmap -summary, while the lines were held"
    cat "$SCRATCH/vmmap.txt"; } >>"$out"
}
many 1000
many 10000

{ header "python3 code/ch01-one-caller/byhand.py --answers ($(python3 --version))"
  python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$CH-test.txt"
grep -q '^mela 0\.1\.0$' "$RAW/$CH-limits.txt"
grep -q 'the same 88 bytes came back' "$RAW/$CH-one-phone.txt"
grep -q 'phone 1 hung up, 88 bytes' "$RAW/$CH-one-phone.txt"
grep -q '^the desk, testing$' "$RAW/$CH-nc.txt"
grep -q '^ghat 3, is anyone there?$' "$RAW/$CH-nc.txt"
grep -q 'phone 1 hung up, 25 bytes' "$RAW/$CH-nc.txt"
grep -q 'phone 2 hung up, 18 bytes' "$RAW/$CH-nc.txt"
grep -q 'the same 25 bytes came back' "$RAW/$CH-second-phone.txt"
grep -q 'the same 88 bytes came back' "$RAW/$CH-second-phone.txt"
grep -q '^3u 127.0.0.1:2300 (LISTEN)$' "$RAW/$CH-second-phone.txt"
grep -q '^threads 1$' "$RAW/$CH-second-phone.txt"
grep -q "2 phones connected, 1 replied, 0 refused" "$RAW/$CH-count-one.txt"
grep -q "first error: no reply in 10 s" "$RAW/$CH-count-one.txt"
grep -q 'the same 25 bytes came back' "$RAW/$CH-threads-two.txt"
for n in 1000 10000; do
  [ "$(grep -c "^run .*: $n phones in" "$RAW/$CH-threads-$n.txt")" -eq "$RUNS" ]
  [ "$(grep -c "threads $((n + 2));" "$RAW/$CH-threads-$n.txt")" -eq "$RUNS" ]
  grep -q "$n phones connected, $n replied, 0 refused" "$RAW/$CH-threads-$n.txt"
done
grep -q '^§1' "$RAW/$CH-byhand.txt"
# The second phone waited for the first: its reply came after 2 s or more.
awk '/^## terminal 3/{t=1} t && /came back at/{sub(/ ms/,""); if ($NF+0 < 2000) exit 1}' \
  "$RAW/$CH-second-phone.txt"
# With a thread per phone it did not: its reply came in under 1 s.
awk '/^## terminal 3/{t=1} t && /came back at/{sub(/ ms/,""); if ($NF+0 >= 1000) exit 1}' \
  "$RAW/$CH-threads-two.txt"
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
