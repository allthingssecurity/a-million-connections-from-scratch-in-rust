#!/bin/sh
# Chapter 4, "Only the lamps that are lit": reruns every run the chapter
# quotes, each into results/raw/ch04-NAME.txt (the lab VM's into
# results/raw/ch04-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch04-only-the-lit-lamps/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1 SIZES=100 VM_SIZES=100 POLL_SIZES=100)
#   sh code/ch04-only-the-lit-lamps/run.sh mac    the Mac only
#   sh code/ch04-only-the-lit-lamps/run.sh vm     inside the lab VM (the
#                                                 Mac part runs it there
#                                                 with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1 (the Mac: port 2300; the VM: 10000 and 10001) and
# stops it, even when a step fails (the trap), and stays at or below
# 10,000 connections on the Mac; the 100,000 run is in the VM. About 25
# minutes on the Mac and 20 in the VM. RUNS=1 makes a quick pass.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch04
SLUG=ch04-only-the-lit-lamps
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-5}
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PORT=$PORT_ECHO KERNEL=kqueue PRE=$CH
    SIZES=${SIZES:-100 1000 10000} ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT KERNEL=epoll PRE=$CH-vm
    SIZES=${SIZES:-100 1000 10000 100000}
    POLL_SIZES=${POLL_SIZES:-100 1000 10000} ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac

busy() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport >= :$PORT and sport <= :$((PORT + 9)) )" | grep -q .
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
# server ARGS...: mela echo in the background, its log in $SCRATCH.
server() {
  : >"$SCRATCH/server.log"
  "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" listening
}
# traced ARGS...: the same, run under strace (the VM only; no sudo: the
# server is strace's own child).
traced() {
  : >"$SCRATCH/server.log"
  strace -f -tt -o "$SCRATCH/strace.txt" -e trace="$TRACE" \
    "$MELA" echo --port "$PORT" "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" listening
}
# its PID: mela's own (under strace, strace's child).
mela_pid() { pgrep -P "$SERVER" mela || echo "$SERVER"; }
stop_server() {
  # Under strace, stop mela first: strace stops when its child does.
  for c in $(pgrep -P "$SERVER" mela); do kill "$c" 2>/dev/null || true; done
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
threads_of() {
  if [ $OS = mac ]; then ps -M -p "$1" | tail -n +2 | wc -l | tr -d ' '
  else ls "/proc/$1/task" | wc -l | tr -d ' '; fi
}
rss_of() { ps -o rss= -p "$1" | tr -d ' '; }
# The bytes waiting in each socket of the server's port, as the kernel
# counts them: netstat on the Mac, ss in the VM (the Recv-Q column).
waiting_in() {
  if [ $OS = mac ]; then
    netstat -an -p tcp | grep -E "^Proto|[.]$PORT .*ESTABLISHED"
  else
    ss -tn state established "( sport = :$PORT or dport = :$PORT )"
  fi
}
# top_count PID: three samples of top, 2 s apart (the Mac only): the
# process's CPU share, its system calls so far (SYSBSD) and its CPU time.
top_count() {
  top -l 3 -s 2 -pid "$1" -stats pid,cpu,sysbsd,time,threads 2>/dev/null |
    grep -E "^ *(PID|$1) "
}
# A hung-up line keeps its port number busy for a while (30 s on macOS):
# after a run with thousands of phones, wait before the next one.
cool() {
  if [ $OS = mac ]; then [ "$1" -lt 3000 ] || sleep 35
  else [ "$1" -lt 3000 ] || sleep 5; fi
}
# median FILE: the median of the numbers in FILE, one a line.
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
# ports N: the server's ports for N phones. In the VM the kernel numbers a
# phone's end of each call from 1024 to 65535 (the limits part of the lab
# setup), about 64,000 calls to one port; 100,000 phones need two.
ports() { if [ "$1" -gt 60000 ]; then echo 2; else echo 1; fi; }
if [ $OS = mac ]; then ulimit -n 20000; else ulimit -n 250000; fi

# rate MODE N: one run. A fresh server (--kqueue, --epoll or --poll);
# Chetan's tool holds N-1 silent phones; 2 s later the idle report line;
# then the desk sends 500 lines, one every 10 ms (100 a second), while top
# counts (the Mac). One summary line.
rate() {
  mode=$1 n=$2 np=$(ports "$2")
  if [ "$mode" = --poll ]; then server --poll; else server "$mode" --ports "$np"; fi
  "$MELA" load --port "$PORT" --ports "$np" --phones $((n - 1)) --hold 14 \
    >"$SCRATCH/load.log" 2>&1 &
  L=$!
  PIDS="$PIDS $L"
  wait_for "$SCRATCH/load.log" holding
  sleep 2.2
  idle=$(grep "phones on the line: $((n - 1)), threads: 2; a second: 0 wake" \
    "$SCRATCH/server.log" | tail -n 1 | sed 's/.*; CPU \([0-9.]*\)%.*/\1/')
  rss=$(rss_of "$SERVER")
  th=$(threads_of "$SERVER")
  mark=$(wc -l <"$SCRATCH/server.log" | tr -d " ")
  if [ $OS = mac ]; then
    top_count "$SERVER" >"$SCRATCH/top.txt" &
    T=$!
  fi
  "$MELA" call --port "$PORT" --times 500 --every 10 >"$SCRATCH/desk.log"
  [ $OS = vm ] || wait "$T"
  wait "$L"
  stop_server
  # The report lines of the seconds the desk was talking (100 wake-ups or
  # so a second), and the median of each column over those seconds.
  tail -n +"$mark" "$SCRATCH/server.log" |
    grep "phones on the line: $n, threads: 2; a second: [0-9][0-9]* wake" |
    awk -F'a second: ' '{split($2, w, " "); if (w[1] >= 90) print}' \
      >"$SCRATCH/talk.txt"
  for k in wake looked cpu kernel mela us; do
    case $k in
      wake) sed 's/.*a second: \([0-9]*\) wake-ups.*/\1/' ;;
      looked) sed 's/.*wake-ups, \([0-9]*\) lines looked at.*/\1/' ;;
      cpu) sed 's/.*; CPU \([0-9.]*\)% .*/\1/' ;;
      kernel) sed 's/.*(kernel \([0-9.]*\)%.*/\1/' ;;
      mela) sed 's/.*, mela \([0-9.]*\)%).*/\1/' ;;
      us) sed 's/.*, \([0-9.]*\) µs a wake-up.*/\1/' ;;
    esac <"$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
    eval "m_$k=\$(median \"\$SCRATCH/col.txt\")"
  done
  secs=$(sed -n 's/.*refused, in \([0-9.]*\) s/\1/p' "$SCRATCH/load.log")
  desk=$(sed -n 's/.*each back in: //p' "$SCRATCH/desk.log")
  tops=-
  if [ $OS = mac ]; then
    top1=$(sed -n 4p "$SCRATCH/top.txt" | awk '{print "SYSBSD " $3 ", TIME " $4}')
    top2=$(sed -n 6p "$SCRATCH/top.txt" | awk '{print "SYSBSD " $3 ", TIME " $4}')
    tops="$top1, then $top2"
  fi
  echo "$n phones: $((n - 1)) up in $secs s; threads $th; resident $rss KiB;" \
    "idle: CPU $idle%; talking: $m_wake wake-ups a second, $m_looked lines" \
    "looked at, CPU $m_cpu% (kernel $m_kernel%, mela $m_mela%), $m_us µs a" \
    "wake-up ($(wc -l <"$SCRATCH/talk.txt" | tr -d ' ') seconds);" \
    "the desk: $desk; top: $tops"
}

# look MODE N: one run. A fresh server that never waits (timeout 0);
# Chetan's tool holds N silent phones; 3 s later, the last two report
# lines. One summary line.
look() {
  mode=$1 n=$2 np=$(ports "$2")
  if [ "$mode" = --poll ]; then server --poll --wait 0
  else server "$mode" --wait 0 --ports "$np"; fi
  "$MELA" load --port "$PORT" --ports "$np" --phones "$n" --hold 6 \
    >"$SCRATCH/load.log" 2>&1 &
  L=$!
  PIDS="$PIDS $L"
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
  # The CPU time of one call: 1% of a second is 10,000 µs.
  u=$(awk -v c="$c" -v w="$w" 'BEGIN {printf "%.3f", c * 10000 / w}')
  echo "$n phones: $w wait calls a second, CPU $c% (kernel $k%), $u µs a call"
}

# rates MODE NAME SIZES: RUNS runs of rate and of look at each size, into
# results/raw/$PRE-NAME-rate-N.txt and $PRE-NAME-look-N.txt.
rates() {
  mode=$1 name=$2
  shift 2
  for n in "$@"; do
    out=$RAW/$PRE-$name-rate-$n.txt
    { header "mela echo --port $PORT $mode$([ "$(ports "$n")" = 1 ] || echo " --ports 2"); mela load --port $PORT$([ "$(ports "$n")" = 1 ] || echo " --ports 2") --phones $((n - 1)) --hold 14; mela call --port $PORT --times 500 --every 10; ps -o rss= -p PID" timed
      echo "# $RUNS runs; each with a fresh server; $n phones on the line: Chetan's $((n - 1)) silent ones and the desk, sending a line every 10 ms"
    } >"$out"
    r=1
    while [ $r -le "$RUNS" ]; do
      echo "run $r: $(rate "$mode" "$n")" >>"$out"
      r=$((r + 1))
      cool "$n"
    done
    { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
      echo "## the last run: the desk"; cat "$SCRATCH/desk.log"
      [ $OS = vm ] || { echo "## the last run: top"; cat "$SCRATCH/top.txt"; }
      echo "## the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"

    out=$RAW/$PRE-$name-look-$n.txt
    { header "mela echo --port $PORT $mode --wait 0; mela load --port $PORT --phones $n --hold 6" timed
      echo "# $RUNS runs; each with a fresh server; the wait never waits; all $n phones silent; the median of two report lines per run"
    } >"$out"
    r=1
    while [ $r -le "$RUNS" ]; do
      echo "run $r: $(look "$mode" "$n")" >>"$out"
      r=$((r + 1))
      cool "$n"
    done
    { echo "## the last run: Chetan's tool"; cat "$SCRATCH/load.log"
      echo "## the last run: the server"; tail -n 5 "$SCRATCH/server.log"; } >>"$out"
  done
}

# slow: one phone in slow motion. ghat 3 calls and holds 2 s; the desk
# calls while it holds. In the VM the server runs under strace.
slow() {
  if [ $OS = mac ]; then server --kqueue --show
  else TRACE=epoll_create1,epoll_ctl,epoll_pwait,accept4,recvfrom,sendto; traced --epoll --show; fi
  "$MELA" call --port "$PORT" --hold 2 "ghat 3, is anyone there?" \
    >"$SCRATCH/phone1.log" &
  P1=$!
  PIDS="$PIDS $P1"
  wait_for "$SCRATCH/phone1.log" holding
  sleep 0.3
  "$MELA" call --port "$PORT" >"$SCRATCH/phone2.log"
  wait "$P1"
  sleep 0.5
  th=$(threads_of "$(mela_pid)")
  stop_server
  { header "mela echo --port $PORT --$KERNEL --show; mela call --port $PORT --hold 2 \"ghat 3, is anyone there?\"; mela call --port $PORT" timed
    echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
    echo "## terminal 2: ghat 3"; cat "$SCRATCH/phone1.log"
    echo "## terminal 3: the desk"; cat "$SCRATCH/phone2.log"
    echo "## threads $th"
    if [ $OS = vm ]; then
      echo "## strace -f -tt -e trace=$TRACE (the server's system calls; pid scrubbed to <pid>)"
      sed 's/^[0-9]* /<pid> /' "$SCRATCH/strace.txt"
    fi
  } >"$RAW/$PRE-slow.txt"
}

# photo NAME ARGS...: the desk sends Gudiya's photo, 30,720 bytes, to a
# server started with ARGS, and holds the line 3 s; while it holds, the
# bytes waiting in the server's socket. The server stops a second after
# the desk hangs up, so its log shows what the hang-up did.
photo() {
  name=$1
  shift
  if [ $OS = vm ] && [ "$name" = karan ]; then
    TRACE=epoll_ctl,epoll_pwait,accept4,recvfrom,sendto
    traced "$@" --show
  else
    server "$@" --show
  fi
  set +e
  "$MELA" call --port "$PORT" --photo --hold 3 >"$SCRATCH/desk.log" 2>&1 &
  D=$!
  PIDS="$PIDS $D"
  wait_for "$SCRATCH/desk.log" holding
  sleep 1
  waiting_in >"$SCRATCH/waiting.txt"
  wait "$D"
  sleep 1
  stop_server
  set -e
  { header "mela echo --port $PORT $* --show; mela call --port $PORT --photo --hold 3; $([ $OS = mac ] && echo "netstat -an -p tcp (ESTABLISHED lines)" || echo "ss -tn state established") while the desk holds" timed
    echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
    echo "## terminal 2: the desk"; cat "$SCRATCH/desk.log"
    echo "## while the desk holds: the bytes waiting in each socket (Recv-Q)"
    cat "$SCRATCH/waiting.txt"
    if [ $OS = vm ] && [ "$name" = karan ]; then
      echo "## strace -f -tt -e trace=$TRACE (the server's system calls; pid scrubbed to <pid>)"
      sed 's/^[0-9]* /<pid> /' "$SCRATCH/strace.txt"
    fi
  } >"$RAW/$PRE-photo-$name.txt"
}

# karan_ten: Karan's drop ten times, each with a fresh server, the desk
# hanging up at once (--hold 0): how many of the photo's bytes came back.
karan_ten() {
  out=$RAW/$PRE-photo-karan-ten.txt
  { header "10 runs of: mela echo --port $PORT --$KERNEL --edge; mela call --port $PORT --photo --hold 0" timed
    echo "# 10 runs; each with a fresh server; what the desk's line \"waited 10 s: ...\" said"
  } >"$out"
  r=1
  while [ $r -le 10 ]; do
    server --$KERNEL --edge
    set +e
    "$MELA" call --port "$PORT" --photo --hold 0 >"$SCRATCH/desk.log" 2>&1
    set -e
    stop_server
    echo "run $r: $(sed -n 's/.*waited 10 s: \([0-9]* of 30720 bytes came back\).*/\1/p' "$SCRATCH/desk.log")" >>"$out"
    r=$((r + 1))
  done
  echo "## how many runs gave each count" >>"$out"
  sed -n 's/^run [0-9]*: //p' "$out" | sort | uniq -c >>"$out"
}

# trace N: the VM only. The epoll server under strace, N-1 silent phones,
# the desk's 500 lines; then what epoll_pwait returned while the desk
# talked.
trace() {
  n=$1
  TRACE=epoll_pwait,recvfrom,sendto
  traced --epoll
  "$MELA" load --port "$PORT" --phones $((n - 1)) --hold 10 >"$SCRATCH/load.log" 2>&1 &
  L=$!
  PIDS="$PIDS $L"
  wait_for "$SCRATCH/load.log" holding
  sleep 1
  mark=$(wc -l <"$SCRATCH/strace.txt" | tr -d " ")
  "$MELA" call --port "$PORT" --times 500 --every 10 >"$SCRATCH/desk.log"
  end=$(wc -l <"$SCRATCH/strace.txt" | tr -d " ")
  wait "$L"
  stop_server
  sed -n "$((mark + 1)),${end}p" "$SCRATCH/strace.txt" | sed 's/^[0-9]* /<pid> /' \
    >"$SCRATCH/window.txt"
  { header "strace -f -tt -e trace=$TRACE mela echo --port $PORT --epoll; mela load --port $PORT --phones $((n - 1)) --hold 10; mela call --port $PORT --times 500 --every 10" timed
    echo "## Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the desk"; cat "$SCRATCH/desk.log"
    echo "## while the desk talked: system calls by name, and what epoll_pwait returned"
    for c in epoll_pwait recvfrom sendto; do
      echo "$c: $(grep -c " $c(" "$SCRATCH/window.txt") calls"
    done
    grep " epoll_pwait(" "$SCRATCH/window.txt" | grep -o ' = [0-9]*$' | sort | uniq -c |
      awk '{print "epoll_pwait returned " $3 ": " $1 " times"}'
    echo "## the first lines of that window"
    head -n 12 "$SCRATCH/window.txt"
  } >"$RAW/$PRE-trace-$n.txt"
}

# --- the Mac's part, or the VM's (ONLY=photos: the three photo runs) ---
if [ "${ONLY:-}" = photos ]; then
  photo lamp --$KERNEL
  photo karan --$KERNEL --edge
  photo drain --$KERNEL --edge --drain
  karan_ten
elif [ "$PART" != vm ]; then
  { header "cargo test -q (in code/)"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
  } >"$RAW/$CH-test.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"

  # The opening: chapter 3's poll server, 10,000 phones, the desk talking.
  { header "mela echo --poll; mela load --phones 9999 --hold 14; mela call --times 500 --every 10 (chapter 3's server, on mela 0.4.0)" timed
    echo "# 1 run"
    echo "run 1: $(rate --poll 10000)"
    echo "## Chetan's tool"; cat "$SCRATCH/load.log"
    echo "## the desk"; cat "$SCRATCH/desk.log"
    echo "## the server"; cat "$SCRATCH/server.log"
  } >"$RAW/$CH-wall.txt"
  cool 10000

  slow
  photo lamp --kqueue
  photo karan --kqueue --edge
  photo drain --kqueue --edge --drain
  karan_ten
  rates --kqueue kqueue $SIZES

  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  { header "cargo test -q (in code/); sh code/tools/mela-check.sh"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
    sh tools/mela-check.sh 2>&1 | tail -n 1
  } >"$RAW/$PRE-test.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  slow
  photo lamp --epoll
  photo karan --epoll --edge
  photo drain --epoll --edge --drain
  karan_ten
  trace 10000
  rates --epoll epoll $SIZES
  rates --poll poll $POLL_SIZES
fi

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
grep -q '^mela 0\.4\.0$' "$RAW/$PRE-version.txt"
grep -q 'read and write phone 2 -> 88 bytes' "$RAW/$PRE-slow.txt"
grep -q 'read phone 1 -> 0: hung up' "$RAW/$PRE-slow.txt"
grep -q 'the same 88 bytes came back' "$RAW/$PRE-slow.txt"
grep -q "^## threads 1$" "$RAW/$PRE-slow.txt"
grep -q 'the same 30720 bytes came back' "$RAW/$PRE-photo-lamp.txt"
grep -q 'the same 30720 bytes came back' "$RAW/$PRE-photo-drain.txt"
grep -q 'read phone 1 -> not now' "$RAW/$PRE-photo-drain.txt"
grep -q 'waited 10 s: [0-9]* of 30720 bytes came back' "$RAW/$PRE-photo-karan.txt"
grep -q 'mela: error: [0-9]* of 30720 bytes came back' "$RAW/$PRE-photo-karan.txt"
[ "$(grep -c '^run [0-9]*: [0-9]* of 30720 bytes came back$' "$RAW/$PRE-photo-karan-ten.txt")" -eq 10 ]
if grep -q '^run [0-9]*: 30720 of 30720' "$RAW/$PRE-photo-karan-ten.txt"; then
  echo "$CH: Karan's edge-triggered server sent the whole photo back" >&2; exit 1
fi
grep -q 'phone 1 -> .*: hung up' "$RAW/$PRE-photo-karan.txt"
if grep -q 'the same 30720 bytes came back' "$RAW/$PRE-photo-karan.txt"; then
  echo "$CH: Karan's edge-triggered server sent the whole photo back" >&2; exit 1
fi
for n in $SIZES; do
  f=$RAW/$PRE-$KERNEL-rate-$n.txt
  [ "$(grep -c "^run .*: $n phones: $((n - 1)) up in .* threads 2;.* idle: CPU 0\.0[0-9]%" "$f")" -eq "$RUNS" ]
  grep -q "$((n - 1)) phones connected, $((n - 1)) replied, 0 refused" "$f"
  grep -q "500 more lines, each back in" "$f"
  [ "$(grep -c "^run .*: $n phones: .* wait calls a second" "$RAW/$PRE-$KERNEL-look-$n.txt")" -eq "$RUNS" ]
done
if [ $OS = mac ]; then
  grep -q '9999 phones connected, 9999 replied, 0 refused' "$RAW/$CH-wall.txt"
  grep -q '^§4' "$RAW/$CH-byhand.txt"
else
  grep -q 'epoll_pwait(' "$RAW/$PRE-slow.txt"
  grep -q '^epoll_pwait returned 1: ' "$RAW/$PRE-trace-10000.txt"
  grep -q 'mela: builds clean' "$RAW/$PRE-test.txt"
fi
if grep -q 'replies that did not fit' "$RAW/$PRE"-*.txt; then
  echo "$CH: a reply did not fit" >&2; exit 1
fi
# No home folder, login name or host name in a results file. (The VM's
# setup record, ch04-vm-setup.txt, is written by hand on the Mac, where it
# is checked; inside the VM it names the VM's own user, lima.)
for f in "$RAW/$PRE"-*.txt; do
  [ "$f" != "$RAW/$CH-vm-setup.txt" ] || continue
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
    "CARGO_TARGET_DIR=\$HOME/work/target RUNS=$RUNS ${ONLY:+ONLY=$ONLY} ${VM_SIZES:+SIZES='$VM_SIZES'} ${POLL_SIZES:+POLL_SIZES='$POLL_SIZES'} sh code/$SLUG/run.sh vm 1>&2 &&
     tar -C results/raw -cf - \$(cd results/raw && ls $CH-vm-*)" |
    tar -C "$RAW" -xf -
  for f in "$RAW/$CH"-vm-*.txt; do
    if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
      echo "$CH: $f names the home folder, the login or the host" >&2
      exit 1
    fi
  done
  grep -q 'epoll_pwait returned 1: ' "$RAW/$CH-vm-trace-10000.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
