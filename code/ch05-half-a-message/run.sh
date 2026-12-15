#!/bin/sh
# Chapter 5, "Half a message": reruns every run the chapter quotes, each
# into results/raw/ch05-NAME.txt (the lab VM's into
# results/raw/ch05-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch05-half-a-message/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1)
#   sh code/ch05-half-a-message/run.sh mac    the Mac only
#   sh code/ch05-half-a-message/run.sh vm     inside the lab VM (the Mac
#                                             part runs it there with
#                                             linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1 (the Mac: port 2300; the VM: 10000) and stops it,
# even when a step fails (the trap), and stays at 1,000 connections. The
# slow phone's runs each last 10 s and grow the server's memory by about 3
# MB a second at most (Karan's run: about 30 MB in all). About 12 minutes
# on the Mac and 8 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch05
SLUG=ch05-half-a-message
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-5}
SECS=${SECS:-10}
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
# traced ARGS...: the same under strace (the VM only; no sudo: the server
# is strace's own child).
traced() {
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
# The bytes waiting in each socket of the server's port, as the kernel
# counts them: netstat on the Mac, ss in the VM (Recv-Q and Send-Q).
waiting_in() {
  if [ $OS = mac ]; then
    netstat -an -p tcp | grep -E "^Proto|[.]$PORT .*ESTABLISHED"
  else
    ss -tn state established "( sport = :$PORT or dport = :$PORT )"
  fi
}
# median FILE: the median of the numbers in FILE, one a line.
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
if [ $OS = mac ]; then ulimit -n 20000; else ulimit -n 250000; fi

# The slow phone's settings: a photo every 10 ms (100 a second), and the
# replies read 4,096 bytes at a time, 20 ms apart.
SLOWPHONE="--gap 10 --read 4096 --read-gap 20"

# --- the opening: chapter 4's server and the phone on the weak network ---
wall() {
  server --$KERNEL --show
  "$MELA" weak --port "$PORT" >"$SCRATCH/phone.log" 2>&1 || true
  sleep 0.3
  stop_server
  cp "$SCRATCH/server.log" "$SCRATCH/pieces.log"
  cp "$SCRATCH/phone.log" "$SCRATCH/pieces-phone.log"
  server --$KERNEL
  "$MELA" weak --port "$PORT" $SLOWPHONE --for 6 >"$SCRATCH/phone.log" 2>&1 || true
  sleep 1.2
  stop_server
  { header "mela echo --port $PORT --$KERNEL --show; mela weak --port $PORT; then mela echo --port $PORT --$KERNEL; mela weak --port $PORT $SLOWPHONE --for 6 (chapter 4's server, on mela 0.5.0)" timed
    echo "## terminal 1: chapter 4's server, --show"; cat "$SCRATCH/pieces.log"
    echo "## terminal 2: the phone at ghat 9, two messages in pieces"; cat "$SCRATCH/pieces-phone.log"
    echo "## terminal 1: chapter 4's server"; cat "$SCRATCH/server.log"
    echo "## terminal 2: the slow phone"; cat "$SCRATCH/phone.log"
  } >"$RAW/$PRE-wall.txt"
}

# --- 5.3 and 5.4: one phone in slow motion ---
slow() {
  if [ $OS = mac ]; then server --kqueue --messages --sndbuf 8192 --show
  else TRACE=epoll_ctl,epoll_pwait,accept4,recvfrom,sendto,setsockopt,getsockopt
    traced --epoll --messages --sndbuf 8192 --show; fi
  "$MELA" weak --port "$PORT" >"$SCRATCH/phone.log" 2>&1
  sleep 0.5
  stop_server
  { header "mela echo --port $PORT --$KERNEL --messages --sndbuf 8192 --show; mela weak --port $PORT" timed
    echo "## terminal 1: the server"; cat "$SCRATCH/server.log"
    echo "## terminal 2: the phone at ghat 9"; cat "$SCRATCH/phone.log"
    if [ $OS = vm ]; then
      echo "## strace -f -tt -e trace=$TRACE (the server's system calls; pid scrubbed to <pid>)"
      sed 's/^[0-9]* /<pid> /' "$SCRATCH/strace.txt"
    fi
  } >"$RAW/$PRE-slow.txt"
}

# --- 5.8 (the VM only): the slow phone against a cap, under strace: the
# partial sendto calls, and epoll_ctl asking for room to write and no
# longer asking for something to read ---
capped_trace() {
  TRACE=epoll_ctl,sendto
  traced --epoll --messages --cap 65536
  "$MELA" weak --port "$PORT" $SLOWPHONE --for 3 >"$SCRATCH/phone.log" 2>&1 || true
  sleep 1.2
  stop_server
  t=$SCRATCH/strace.txt
  { header "strace -f -tt -e trace=$TRACE mela echo --port $PORT --epoll --messages --cap 65536; mela weak --port $PORT $SLOWPHONE --for 3" timed
    echo "## counts"
    echo "sendto calls: $(grep -c 'sendto(' "$t")"
    echo "sendto that took every byte asked: $(awk '/sendto\(/ && match($0, /, ([0-9]+), MSG_NOSIGNAL, NULL, 0\) = ([0-9]+)$/, m) && m[1] == m[2]' "$t" | wc -l | tr -d ' ')"
    echo "sendto that took part: $(awk '/sendto\(/ && match($0, /, ([0-9]+), MSG_NOSIGNAL, NULL, 0\) = ([0-9]+)$/, m) && m[1] != m[2]' "$t" | wc -l | tr -d ' ')"
    echo "sendto that said EAGAIN: $(grep 'sendto(' "$t" | grep -c 'EAGAIN')"
    for ev in 'EPOLLIN|EPOLLOUT' 'EPOLLOUT' 'EPOLLIN'; do
      echo "epoll_ctl(EPOLL_CTL_MOD) to {events=$ev}: $(grep -c "EPOLL_CTL_MOD, [0-9]*, {events=$ev," "$t")"
    done
    echo "## the slow phone"; cat "$SCRATCH/phone.log"
    echo "## the server"; cat "$SCRATCH/server.log"
    echo "## strace (pid scrubbed to <pid>)"
    sed 's/^[0-9]* /<pid> /' "$t"
  } >"$RAW/$PRE-trace.txt"
}

# --- 5.5: asking for room to write all the time ---
# writable MODE: one run. A fresh server; Chetan's 999 silent phones
# (framed); 2 s of silence; then the desk's 500 lines, one every 10 ms.
# One summary line.
writable() {
  server --$KERNEL --messages $1
  "$MELA" load --port "$PORT" --framed --phones 999 --hold 12 \
    >"$SCRATCH/load.log" 2>&1 &
  L=$!
  PIDS="$PIDS $L"
  wait_for "$SCRATCH/load.log" holding
  sleep 2.2
  mark=$(wc -l <"$SCRATCH/server.log" | tr -d " ")
  "$MELA" call --port "$PORT" --framed --times 500 --every 10 >"$SCRATCH/desk.log"
  wait "$L"
  stop_server
  quiet=$(grep "phones on the line: 999, " "$SCRATCH/server.log" | tail -n 1)
  tail -n +"$mark" "$SCRATCH/server.log" | grep "phones on the line: 1000, " |
    sed '1d;$d' >"$SCRATCH/talk.txt"
  f() { sed "s/.*$1.*/\\1/"; }
  qw=$(echo "$quiet" | f 'a second: \([0-9]*\) wake-ups')
  ql=$(echo "$quiet" | f 'wake-ups, \([0-9]*\) lines looked at')
  qc=$(echo "$quiet" | f '; CPU \([0-9.]*\)% ')
  for k in wake looked nothing cpu; do
    case $k in
      wake) f 'a second: \([0-9]*\) wake-ups' ;;
      looked) f 'wake-ups, \([0-9]*\) lines looked at' ;;
      nothing) f ', \([0-9]*\) with nothing to write' ;;
      cpu) f '; CPU \([0-9.]*\)% ' ;;
    esac <"$SCRATCH/talk.txt" >"$SCRATCH/col.txt"
    eval "m_$k=\$(median \"\$SCRATCH/col.txt\")"
  done
  desk=$(sed -n 's/.*each back in: //p' "$SCRATCH/desk.log")
  echo "999 silent: $qw wake-ups a second, $ql lines looked at, CPU $qc%;" \
    "the desk talking: $m_wake wake-ups a second, $m_looked lines looked at" \
    "($m_nothing with nothing to write), CPU $m_cpu%" \
    "($(wc -l <"$SCRATCH/talk.txt" | tr -d ' ') seconds); the desk: $desk"
}
writables() {
  out=$RAW/$PRE-writable.txt
  { header "mela echo --port $PORT --$KERNEL --messages [--always-writable]; mela load --port $PORT --framed --phones 999 --hold 12; mela call --port $PORT --framed --times 500 --every 10" timed
    echo "# $RUNS runs of each, each with a fresh server; 1,000 phones on the line: Chetan's 999 silent ones and the desk, which sends a line every 10 ms after 2 s of silence"
  } >"$out"
  for mode in only always; do
    r=1
    while [ $r -le "$RUNS" ]; do
      if [ $mode = only ]; then a=; else a=--always-writable; fi
      echo "$mode, run $r: $(writable "$a")" >>"$out"
      r=$((r + 1))
      [ $OS = vm ] || sleep 5
    done
    { echo "## $mode, the last run: Chetan's tool"; cat "$SCRATCH/load.log"
      echo "## $mode, the last run: the desk"; cat "$SCRATCH/desk.log"
      echo "## $mode, the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"
  done
}

# --- 5.6 and 5.7: the slow phone, against no cap, a cap with a pause, and
# a cap with a hang-up ---
# slowphone NAME ARGS...: one run of SECS seconds; at 5 s, the bytes the
# kernel holds. One summary line.
slowphone() {
  name=$1
  shift
  server --$KERNEL --messages "$@"
  ( sleep 5; waiting_in >"$SCRATCH/waiting.txt" ) &
  W=$!
  "$MELA" weak --port "$PORT" $SLOWPHONE --for "$SECS" >"$SCRATCH/phone.log" 2>&1 || true
  wait "$W" 2>/dev/null || true
  sleep 1.2
  stop_server
  grep "phones on the line: 1, " "$SCRATCH/server.log" >"$SCRATCH/talk.txt" || true
  most() { sed "s/.*$1.*/\\1/" "$SCRATCH/talk.txt" | sort -n | tail -n 1; }
  first() { sed -n "1s/.*$1.*/\\1/p" "$SCRATCH/talk.txt"; }
  last() { sed -n "\$s/.*$1.*/\\1/p" "$SCRATCH/talk.txt"; }
  q='queued \([0-9]*\) bytes'
  i=', \([0-9]*\) in input buffers'
  r='resident \([0-9]*\) KiB'
  sent=$(sed -n 's/.*: sent \([0-9]*\) photos, .*/\1/p' "$SCRATCH/phone.log")
  back=$(sed -n 's/.*photos, [0-9]* bytes; \([0-9]*\) bytes back.*/\1/p' "$SCRATCH/phone.log")
  wait_ms=$(sed -n 's/.*the longest send waited \([0-9]*\) ms/\1/p' "$SCRATCH/phone.log" | tail -n 1)
  hung=$(grep -c "hung up\|reset" "$SCRATCH/phone.log" || true)
  if [ $OS = mac ]; then
    sq=$(awk -v p=".$PORT" '$4 ~ p"$" {print $3}' "$SCRATCH/waiting.txt")
    rq=$(awk -v p=".$PORT" '$5 ~ p"$" {print $2}' "$SCRATCH/waiting.txt")
    srq=$(awk -v p=".$PORT" '$4 ~ p"$" {print $2}' "$SCRATCH/waiting.txt")
    psq=$(awk -v p=".$PORT" '$5 ~ p"$" {print $3}' "$SCRATCH/waiting.txt")
  else
    sq=$(awk -v p=":$PORT" '$3 ~ p"$" {print $2}' "$SCRATCH/waiting.txt")
    rq=$(awk -v p=":$PORT" '$4 ~ p"$" {print $1}' "$SCRATCH/waiting.txt")
    srq=$(awk -v p=":$PORT" '$3 ~ p"$" {print $1}' "$SCRATCH/waiting.txt")
    psq=$(awk -v p=":$PORT" '$4 ~ p"$" {print $2}' "$SCRATCH/waiting.txt")
  fi
  if [ -s "$SCRATCH/talk.txt" ]; then
    seen="server first second: queued $(first "$q") bytes, resident $(first "$r") KiB;
 last second: queued $(last "$q") bytes, resident $(last "$r") KiB;
 most: queued $(most "$q") bytes, in input buffers $(most "$i") bytes,
 resident $(most "$r") KiB ($(wc -l <"$SCRATCH/talk.txt" | tr -d ' ') seconds);"
  else
    seen="server: the phone was gone before its first once-a-second report;"
  fi
  echo "$name: sent ${sent:-0} photos in $SECS s, ${back:-0} bytes back;" \
    "the longest send waited ${wait_ms:-0} ms; hung up on: $hung;" \
    $seen \
    "kernel at 5 s: server Send-Q ${sq:--} Recv-Q ${srq:--}, phone Recv-Q ${rq:--} Send-Q ${psq:--}"
}
slowphones() {
  name=$1
  shift
  out=$RAW/$PRE-$name.txt
  { header "mela echo --port $PORT --$KERNEL --messages $*; mela weak --port $PORT $SLOWPHONE --for $SECS; $([ $OS = mac ] && echo "netstat -an -p tcp" || echo "ss -tn state established") at 5 s" timed
    echo "# $RUNS runs, each with a fresh server; one slow phone: a photo every 10 ms, the replies read 4,096 bytes every 20 ms"
  } >"$out"
  r=1
  while [ $r -le "$RUNS" ]; do
    echo "run $r: $(slowphone "$name" "$@")" >>"$out"
    r=$((r + 1))
    sleep 2
  done
  { echo "## the last run: the slow phone"; cat "$SCRATCH/phone.log"
    echo "## the last run: the bytes the kernel held at 5 s"; cat "$SCRATCH/waiting.txt"
    echo "## the last run: the server"; cat "$SCRATCH/server.log"; } >>"$out"
}

# --- the Mac's part, or the VM's ---
if [ "$PART" != vm ]; then
  { header "cargo test -q (in code/)"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
  } >"$RAW/$CH-test.txt"
  { header "cargo test -q buffer (in code/)"
    nice -n 19 cargo test -q -j 2 --lib buffer -- --test-threads 1 2>/dev/null |
      grep -E '^(test |running|test result)'
    nice -n 19 cargo test -j 2 --lib buffer -- --test-threads 1 2>/dev/null |
      grep -E '^test buffer::'
  } >"$RAW/$CH-test-buffer.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  { header "sysctl net.inet.tcp.sendspace net.inet.tcp.recvspace kern.ipc.maxsockbuf net.inet.tcp.autorcvbufmax"
    sysctl net.inet.tcp.sendspace net.inet.tcp.recvspace kern.ipc.maxsockbuf net.inet.tcp.autorcvbufmax
  } >"$RAW/$CH-limits.txt"
else
  { header "cargo test -q (in code/); sh code/tools/mela-check.sh"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
    sh tools/mela-check.sh 2>&1 | tail -n 1
  } >"$RAW/$PRE-test.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  { header "sysctl net.ipv4.tcp_wmem net.ipv4.tcp_rmem net.core.wmem_max net.core.rmem_max"
    sysctl net.ipv4.tcp_wmem net.ipv4.tcp_rmem net.core.wmem_max net.core.rmem_max
  } >"$RAW/$PRE-limits.txt"
fi
wall
slow
writables
slowphones grow
slowphones pause --cap 65536
slowphones drop --cap 65536 --when-full drop
[ $OS = mac ] || capped_trace
if [ "$PART" != vm ]; then
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
fi

# --- the checks: the facts the chapter quotes that do not change ---
grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
grep -q '^mela 0\.5\.0$' "$RAW/$PRE-version.txt"
# The opening: chapter 4's server echoes pieces, and hangs up on the slow
# phone (its reply did not fit).
grep -q 'both messages came back whole' "$RAW/$PRE-wall.txt"
grep -q 'replies that did not fit: 1' "$RAW/$PRE-wall.txt"
# Slow motion: the photo is whole after its last piece; the first write
# of its reply takes part of it; writable is asked for, then dropped.
grep -q 'message 1 from phone 1: 88 bytes, whole' "$RAW/$PRE-slow.txt"
grep -q 'message 2 from phone 1: [0-9]* of 30724 bytes here' "$RAW/$PRE-slow.txt"
grep -q 'message 2 from phone 1: 30720 bytes, whole' "$RAW/$PRE-slow.txt"
grep -q 'both messages came back whole' "$RAW/$PRE-slow.txt"
# Asking only when the queue is not empty: no wake-up while all are silent;
# always: every wake-up for nothing.
[ "$(grep -c '^only, run .*999 silent: 0 wake-ups a second' "$RAW/$PRE-writable.txt")" -eq "$RUNS" ]
[ "$(grep -c '^always, run .*999 silent: [1-9][0-9]* wake-ups a second' "$RAW/$PRE-writable.txt")" -eq "$RUNS" ]
grep -q '999 phones connected, 999 replied, 0 refused' "$RAW/$PRE-writable.txt"
# The slow phone: never hung up on without a cap or with a pause; hung up
# on with a cap and a hang-up.
[ "$(grep -c '^run .*hung up on: 0;' "$RAW/$PRE-grow.txt")" -eq "$RUNS" ]
[ "$(grep -c '^run .*hung up on: 0;' "$RAW/$PRE-pause.txt")" -eq "$RUNS" ]
[ "$(grep -c '^run .*hung up on: [1-9]' "$RAW/$PRE-drop.txt")" -eq "$RUNS" ]
grep -q 'phones hung up on, queue full: 1' "$RAW/$PRE-drop.txt"
if [ $OS = mac ]; then
  grep -q 'a_message_split_across_three_reads ... ok' "$RAW/$CH-test-buffer.txt"
  grep -q '^§5' "$RAW/$CH-byhand.txt"
  # The Mac's room for the replies is 8,192 bytes: the photo's reply goes
  # in four writes, three of them followed by "not now".
  grep -q 'asked 8192, got 8192' "$RAW/$PRE-slow.txt"
  [ "$(grep -c 'write phone 1 -> not now; [0-9]* bytes queued' "$RAW/$PRE-slow.txt")" -eq 3 ]
  grep -q 'phone 1: asking for room to write' "$RAW/$PRE-slow.txt"
  grep -q 'queue empty: no longer asking for room to write' "$RAW/$PRE-slow.txt"
else
  grep -q 'mela: builds clean' "$RAW/$PRE-test.txt"
  # Linux doubles the room asked for (socket(7)).
  grep -q 'asked 8192, got 16384' "$RAW/$PRE-slow.txt"
  # Under the slow phone with a cap: partial sendto calls, EAGAIN, room to
  # write asked for, and reading stopped (EPOLLOUT alone).
  grep -q '^sendto that took part: [1-9]' "$RAW/$PRE-trace.txt"
  grep -q '^sendto that said EAGAIN: [1-9]' "$RAW/$PRE-trace.txt"
  grep -q '^epoll_ctl(EPOLL_CTL_MOD) to {events=EPOLLIN|EPOLLOUT}: [1-9]' "$RAW/$PRE-trace.txt"
  grep -q '^epoll_ctl(EPOLL_CTL_MOD) to {events=EPOLLOUT}: [1-9]' "$RAW/$PRE-trace.txt"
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
    "CARGO_TARGET_DIR=\$HOME/work/target RUNS=$RUNS SECS=$SECS sh code/$SLUG/run.sh vm 1>&2 &&
     tar -C results/raw -cf - \$(cd results/raw && ls $CH-vm-*)" |
    tar -C "$RAW" -xf -
  for f in "$RAW/$CH"-vm-*.txt; do
    if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
      echo "$CH: $f names the home folder, the login or the host" >&2
      exit 1
    fi
  done
  grep -q 'EPOLL_CTL_MOD' "$RAW/$CH-vm-trace.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
