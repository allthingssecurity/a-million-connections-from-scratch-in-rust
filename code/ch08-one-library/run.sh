#!/bin/sh
# Chapter 8, "One library, two kernels": reruns every run the chapter
# quotes, each into results/raw/ch08-NAME.txt (the lab VM's into
# results/raw/ch08-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch08-one-library/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=crowd)
#   sh code/ch08-one-library/run.sh mac    the Mac only
#   sh code/ch08-one-library/run.sh vm     inside the lab VM (the Mac part
#                                          runs it there with linux-box.sh
#                                          run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs (mela, and the
# referee in code/referees/mio-echo, which downloads mio 1.2.6 the first
# time), starts every server on 127.0.0.1 (the Mac: port 2300; the VM:
# 10000 and 10001) and stops it, even when a step fails (the trap). The
# Mac's busiest runs are Chetan's crowds of 10,000 phones (10,000 threads,
# 5 s each); before each, 35 s of rest, until the Mac's ports are free
# again (chapter 4). The VM adds 100,000 quiet phones. About 12 minutes on the Mac
# and 15 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch08
SLUG=ch08-one-library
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
    OS=mac PORT=$PORT_ECHO KERNEL=kqueue OTHER=epoll PRE=$CH CROWDS=${CROWDS:-1000 10000} ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT KERNEL=epoll OTHER=kqueue PRE=$CH-vm CROWDS=${CROWDS:-1000 10000}
    HOLDS=${HOLDS:-1000 10000 100000} ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac
STYLES="callbacks async"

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
    for c in $(pgrep -P "$p"); do kill "$c" 2>/dev/null || true; done
    kill "$p" 2>/dev/null || true
  done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  rm -f "$SCRATCH/register.txt"
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
(cd referees/mio-echo && nice -n 19 cargo build -q --release -j 2)
MELA=$CARGO_TARGET_DIR/release/mela
MIO=$CARGO_TARGET_DIR/release/mio-echo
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
# free_port: in the VM, until the server could bind the port (chapter 6).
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
# desk STYLE ARGS...: mela desk in the background (callbacks, or --async),
# its log in $SCRATCH/server.log; TRACE_ON: under strace -f.
desk() {
  style=$1; shift
  free_port
  : >"$SCRATCH/server.log"
  a=; [ "$style" = async ] && a=--async
  run_bg "$MELA" desk --port "$PORT" $a "$@"
  wait_for "$SCRATCH/server.log" underneath
}
# mio: the referee, in the background.
mio() {
  free_port
  : >"$SCRATCH/server.log"
  run_bg "$MIO" "$PORT"
  wait_for "$SCRATCH/server.log" listening
}
run_bg() {
  if [ -n "${TRACE_ON:-}" ]; then
    strace $TRACE_ON -o "$SCRATCH/strace.txt" "$@" >"$SCRATCH/server.log" 2>&1 &
  else
    "$@" >"$SCRATCH/server.log" 2>&1 &
  fi
  SERVER=$!
  PIDS="$PIDS $SERVER"
}
stop_server() {
  for c in $(pgrep -P "$SERVER"); do kill -INT "$c" 2>/dev/null || true; done
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
# room N: before a run of N phones on the Mac, rest 35 s if the runs since
# the last rest would take more than 12,000 of the Mac's 16,384 ports for a
# phone's own end (each stays taken for 30 s after its call, chapter 4).
# The VM has 64,512 of them and reuses them at once on 127.0.0.1.
USED=0
room() {
  [ $OS = mac ] || return 0
  if [ $((USED + $1)) -gt 12000 ]; then sleep 35; USED=0; fi
  USED=$((USED + $1))
}
cool() {
  [ $OS = vm ] || return 0
  [ "$1" -lt 3000 ] || sleep 5
}
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
lowest() { sort -n "$1" | head -n 1; }
highest() { sort -n "$1" | tail -n 1; }
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(lowest "$1") to $(highest "$1"))"
}
# resident: the server's resident memory in KiB, from its last report.
resident() { grep 'resident' "$SCRATCH/server.log" | tail -n 1 | sed 's/.*resident \([0-9]*\) KiB.*/\1/'; }
# ports N: the server's ports for N phones (the VM numbers a phone's own
# end from 1024 to 65535: two ports above 60,000 phones, chapter 4).
ports() { if [ "$1" -gt 60000 ]; then echo 2; else echo 1; fi; }
if [ $OS = mac ]; then ulimit -n 20000; else ulimit -n 250000; fi
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }

# --- the opening, 8.1 and 8.3: chapter 7's server wants the kernel's
# name; nothing in the library or in the desk names one ---
cfg() {
  want cfg || return 0
  { header "mela echo --$OTHER --messages (the other kernel's flag); grep -c -E 'cfg\((not\()?target_os' mela/src/*.rs mela/src/sys/*.rs; wc -l"
    "$MELA" echo --$OTHER --messages --port "$PORT" 2>&1 || true
    for f in mela/src/*.rs mela/src/sys/*.rs; do
      n=$(grep -c -E 'cfg\((not\()?target_os' "$f" || true)
      case $f in
        *runtime.rs|*executor.rs|*desk.rs) ;;
        *) [ "$n" -gt 0 ] || continue ;;
      esac
      echo "$f: $n lines that name a kernel, $(wc -l <"$f" | tr -d ' ') lines in all"
    done
  } >"$RAW/$PRE-cfg.txt"
}

# --- 8.2 and 8.7: one phone in slow motion, each way (the register synced) ---
slow() {
  want slow || return 0
  for style in $STYLES; do
    rm -f "$SCRATCH/register.txt"
    desk $style --register "$SCRATCH/register.txt" --show
    sleep 0.3
    { header "mela desk$([ $style = async ] && echo ' --async') --register FILE --show; mela call --framed (one phone, Gudiya's announcement)"
      "$MELA" call --port "$PORT" --framed
      sleep 0.3
      sed "s/127\.0\.0\.1:$PORT/127.0.0.1:PORT/" "$SCRATCH/server.log"
      echo "the register: $(wc -l <"$SCRATCH/register.txt" | tr -d ' ') line"
    } >"$RAW/$PRE-slow-$style.txt"
    stop_server
  done
}

# --- 8.5 and 8.8: the sizes: Karan's state per phone, a task's future ---
sizes() {
  want sizes || return 0
  { header "mela desk, and mela desk --async: the first line of each"
    for style in $STYLES; do
      desk $style
      "$MELA" call --port "$PORT" --framed >/dev/null
      sleep 0.2
      grep -e underneath -e 'first phone' "$SCRATCH/server.log" | sed 's/^mela desk: [0-9.]* s: //'
      stop_server
    done
    nice -n 19 cargo test -q -j 2 --release --lib -- desk::tests::a_phone_task_is_small 2>/dev/null |
      grep '^test result:'
  } >"$RAW/$PRE-sizes.txt"
}

# --- 8.9: Chetan's crowd: N phones, each sending again as soon as its
# receipt is back, 5 s, against each desk (the register not synced, so
# that the loop is measured and not the disk). ---
crowd() {
  want crowd || return 0
  { header "mela desk [--async] --register FILE --no-sync; after 1 s, mela crowd --phones N --for 5; the desk's report" timed
    for n in $CROWDS; do
      for style in $STYLES; do
        : >"$SCRATCH/rate" ; : >"$SCRATCH/median" ; : >"$SCRATCH/bytes"
        for r in $(seq 1 "$RUNS"); do
          rm -f "$SCRATCH/register.txt"
          room "$n"
          desk $style --register "$SCRATCH/register.txt" --no-sync
          sleep 1.2
          base=$(resident)
          out=$(nice -n 19 "$MELA" crowd --port "$PORT" --phones "$n" --for 5 | tail -n 1)
          held=$(grep "phones on the line: $n," "$SCRATCH/server.log" |
            sed 's/.*resident \([0-9]*\) KiB.*/\1/' | sort -n | tail -n 1)
          stop_server
          rate=$(echo "$out" | sed 's/.*back: \([0-9.]*\) a second.*/\1/')
          med=$(echo "$out" | sed 's/.*median \([0-9.]*\) ms.*/\1/')
          per=$(awk -v a="$held" -v b="$base" -v n="$n" 'BEGIN {printf "%.0f", (a - b) * 1024 / n}')
          echo "$style, $n phones, run $r: $out; the desk: resident $base KiB before, $held KiB with the phones on: $per bytes a phone"
          echo "$rate" >>"$SCRATCH/rate"; echo "$med" >>"$SCRATCH/median"; echo "$per" >>"$SCRATCH/bytes"
          cool "$n"
        done
        all_runs "$SCRATCH/rate" "$style, $n phones, messages a second" "a second"
        all_runs "$SCRATCH/median" "$style, $n phones, median time back" ms
        all_runs "$SCRATCH/bytes" "$style, $n phones, memory a phone" bytes
      done
    done
  } >"$RAW/$PRE-crowd.txt"
}

# --- 8.9, the VM: N quiet phones held, memory a phone ---
hold() {
  want hold || return 0
  { header "mela desk [--async] --register FILE --no-sync [--ports 2]; mela load --framed --phones N --hold 3 [--ports 2]; the desk's report" timed
    for n in $HOLDS; do
      np=$(ports "$n")
      for style in $STYLES; do
        : >"$SCRATCH/bytes" ; : >"$SCRATCH/secs"
        for r in $(seq 1 "$RUNS"); do
          rm -f "$SCRATCH/register.txt"
          desk $style --register "$SCRATCH/register.txt" --no-sync --ports "$np"
          sleep 1.2
          base=$(resident)
          out=$("$MELA" load --port "$PORT" --ports "$np" --framed --phones "$n" --hold 3)
          out=$(echo "$out" | head -n 1)
          held=$(grep "phones on the line: $n," "$SCRATCH/server.log" |
            sed 's/.*resident \([0-9]*\) KiB.*/\1/' | sort -n | tail -n 1)
          stop_server
          secs=$(echo "$out" | sed 's/.* in \([0-9.]*\) s$/\1/')
          per=$(awk -v a="$held" -v b="$base" -v n="$n" 'BEGIN {printf "%.0f", (a - b) * 1024 / n}')
          echo "$style, $n phones, run $r: $out; the desk: resident $base KiB before, $held KiB holding them: $per bytes a phone"
          echo "$per" >>"$SCRATCH/bytes"; echo "$secs" >>"$SCRATCH/secs"
          cool "$n"
        done
        all_runs "$SCRATCH/secs" "$style, $n phones, Chetan's time" s
        all_runs "$SCRATCH/bytes" "$style, $n phones, memory a phone" bytes
      done
    done
  } >"$RAW/$PRE-hold.txt"
}

# --- 8.10: the referee: mio's loop and mela's, the same crowd (echo: the
# desk without the register) ---
referee() {
  want referee || return 0
  { header "mio-echo PORT (mio 1.2.6), mela desk, mela desk --async (no register); mela crowd --phones 1000 --for 5" timed
    for who in mio callbacks async; do
      : >"$SCRATCH/rate" ; : >"$SCRATCH/median"
      for r in $(seq 1 "$RUNS"); do
        room 1000
        if [ $who = mio ]; then mio; else desk $who; fi
        out=$(nice -n 19 "$MELA" crowd --port "$PORT" --phones 1000 --for 5 | tail -n 1)
        stop_server
        echo "$who, run $r: $out"
        echo "$out" | sed 's/.*back: \([0-9.]*\) a second.*/\1/' >>"$SCRATCH/rate"
        echo "$out" | sed 's/.*median \([0-9.]*\) ms.*/\1/' >>"$SCRATCH/median"
      done
      all_runs "$SCRATCH/rate" "$who, messages a second" "a second"
      all_runs "$SCRATCH/median" "$who, median time back" ms
    done
  } >"$RAW/$PRE-referee.txt"
}

# DEMANGLE: Rust's symbol names (v0, "_RNv...") as paths, roughly: the
# names inside, each written as its length then its letters (the crate's
# hash, "Cs..._", and the back references, "B..._", left out).
DEMANGLE='import re, sys
for line in sys.stdin:
    m = re.search(r"_R[A-Za-z0-9_]+", line)
    if not m:
        continue
    s = re.sub(r"(Cs|Ms|B)[A-Za-z0-9]*_", "", m.group(0))
    out, i = [], 0
    while i < len(s):
        d = re.match(r"\d+", s[i:])
        if d:
            n, i = int(d.group(0)), i + len(d.group(0))
            if s[i:i + 1] == "_":
                i += 1
            out.append(s[i:i + n])
            i += n
        else:
            i += 1
    print("  " + "::".join(out))'
# --- 8.10, the Mac: where each server's thread is, sampled 2 s while 100
# phones talk (sample(1): no root needed). The top of the stack only. ---
sampled() {
  want sample || return 0
  { header "sample PID 2, while mela crowd --phones 100 --for 4 talks to it: 'Sort by top of stack'"
    for who in mio async; do
      room 100
      if [ $who = mio ]; then mio; else desk $who; fi
      nice -n 19 "$MELA" crowd --port "$PORT" --phones 100 --for 4 >/dev/null &
      c=$!
      sleep 1.5
      sample "$SERVER" 2 -file "$SCRATCH/sample.txt" >/dev/null 2>&1
      wait $c || true
      stop_server
      echo "== $([ $who = mio ] && echo 'mio-echo (mio 1.2.6)' || echo 'mela desk --async')"
      sed -n '/^Sort by top of stack/,/^$/p' "$SCRATCH/sample.txt" | sed 1d |
        sed 's/  *\[0x[0-9a-f,x]*\]//' | head -n 6
      echo "who calls kevent (the two frames above it):"
      grep -B2 ' kevent  (in libsystem_kernel' "$SCRATCH/sample.txt" | head -n 2 |
        python3 -c "$DEMANGLE"
    done
  } >"$RAW/$PRE-sample.txt"
}

# --- 8.10, the VM: strace, the calls to epoll each server makes for one
# phone, and the count of every call while 100 phones talk for 3 s ---
traced() {
  want trace || return 0
  { header "strace -f -e trace=epoll_create1,epoll_ctl,epoll_pwait,eventfd2,accept4 (one phone: mela call --framed); strace -f -c (mela crowd --phones 100 --for 3)"
    for who in mio async; do
      TRACE_ON="-f -e trace=epoll_create1,epoll_ctl,epoll_pwait,eventfd2,accept4"
      if [ $who = mio ]; then mio; else desk $who; fi
      "$MELA" call --port "$PORT" --framed >/dev/null
      sleep 0.3
      stop_server
      echo "== $([ $who = mio ] && echo 'mio-echo (mio 1.2.6)' || echo 'mela desk --async'): one phone"
      sed 's/^[0-9]* *//' "$SCRATCH/strace.txt" | grep -v -e '^+++' -e '^---' -e 'resumed>' |
        grep -v 'epoll_pwait(.*) = 0$' | head -n 14
      TRACE_ON="-f -c -S calls"
      if [ $who = mio ]; then mio; else desk $who; fi
      "$MELA" crowd --port "$PORT" --phones 100 --for 3 | tail -n 1
      sleep 0.3
      stop_server
      echo "== $([ $who = mio ] && echo 'mio-echo' || echo 'mela desk --async'): the calls while 100 phones talk"
      grep -E '^ *% time|^-----|(recvfrom|sendto|read|write|epoll_pwait|epoll_ctl|accept4|ioctl|fcntl)$' "$SCRATCH/strace.txt"
    done
    TRACE_ON=
  } >"$RAW/$PRE-trace.txt"
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  cfg
  sizes
  slow
  referee
  sampled
  crowd
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  { header "cargo test -q (in code/); sh code/tools/mela-check.sh"
    nice -n 19 cargo test -q -j 2 2>/dev/null | grep '^test result:'
    nice -n 19 cargo test -j 2 --lib -- runtime:: executor:: desk:: 2>/dev/null |
      grep -E '^test (runtime|executor|desk)::'
    sh tools/mela-check.sh 2>&1 | tail -n 1
  } >"$RAW/$PRE-test.txt"
  { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  cfg
  sizes
  slow
  referee
  traced
  crowd
  hold
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.8\.0$' "$RAW/$PRE-version.txt"
  # Not one line of the library, the executor or the desk names a kernel.
  [ "$(grep -c ': 0 lines that name a kernel' "$RAW/$PRE-cfg.txt")" -eq 3 ]
  grep -q "^mela: error: this machine has $KERNEL: --$KERNEL$" "$RAW/$PRE-cfg.txt"
  grep -q "^desk on 127.0.0.1:$PORT, $KERNEL underneath; callbacks: 120 bytes" "$RAW/$PRE-sizes.txt"
  grep -q "^desk on 127.0.0.1:$PORT, $KERNEL underneath; async/await: a task per phone;" "$RAW/$PRE-sizes.txt"
  grep -q "^desk: the first phone's task: its future is 352 bytes, and 64 more" "$RAW/$PRE-sizes.txt"
  grep -q '^test result: ok\. 1 passed' "$RAW/$PRE-sizes.txt"
  for style in $STYLES; do
    grep -q 'the same 92 bytes came back' "$RAW/$PRE-slow-$style.txt"
    grep -q '^the register: 1 line$' "$RAW/$PRE-slow-$style.txt"
  done
  grep -q 'callback 2' "$RAW/$PRE-slow-callbacks.txt"
  grep -q 'executor: task 2: are you done?' "$RAW/$PRE-slow-async.txt"
  # Every crowd came back whole: no run ended in an error.
  [ "$(grep -c '^\(callbacks\|async\), [0-9]* phones, run .*messages back' "$RAW/$PRE-crowd.txt")" -eq $((2 * RUNS * $(echo $CROWDS | wc -w))) ]
  [ "$(grep -c '^\(mio\|callbacks\|async\), run .*messages back' "$RAW/$PRE-referee.txt")" -eq $((3 * RUNS)) ]
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  [ "$(grep -c 'kevent' "$RAW/$CH-sample.txt")" -ge 2 ]
  grep -q '^§8' "$RAW/$CH-byhand.txt"
fi
if [ $OS = vm ] && [ -z "$ONLY" ]; then
  grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
  grep -q 'mela: builds clean' "$RAW/$PRE-test.txt"
  # Both put a phone's line on epoll's list once, edge-triggered, for both.
  [ "$(grep -c 'epoll_ctl([0-9]*, EPOLL_CTL_ADD, [0-9]*, {events=.*EPOLLET' "$RAW/$PRE-trace.txt")" -ge 2 ]
  grep -q '^epoll_create1(EPOLL_CLOEXEC)' "$RAW/$PRE-trace.txt"
  # 100,000 quiet phones, every one answered, each way.
  [ "$(grep -c ', 100000 phones, run .*100000 phones connected, 100000 replied' "$RAW/$PRE-hold.txt")" -eq $((2 * RUNS)) ]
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
  grep -q 'EPOLLET' "$RAW/$CH-vm-trace.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
