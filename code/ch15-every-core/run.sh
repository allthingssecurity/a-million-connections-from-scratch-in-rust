#!/bin/sh
# Chapter 15, "Every core (many loops)": reruns every run the chapter
# quotes, each into results/raw/ch15-NAME.txt (the lab VM's into
# results/raw/ch15-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch15-every-core/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=herd)
#   sh code/ch15-every-core/run.sh mac    the Mac only
#   sh code/ch15-every-core/run.sh vm     inside the lab VM (the Mac part
#                                         runs it there with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs and runs a copy
# of mela (another build of the shared target cannot change it under a
# run). Servers listen on 127.0.0.1 (the Mac: 2300, 2354, and 2360 to 2363
# for the shards' own ports, 2390 for Tokio; the VM: 10000 and up), and are
# stopped even when a step fails (the trap). Every database folder is a
# scratch folder under code/lab/out/ch15, deleted after each run. On the
# Mac nothing is pinned (macOS has no taskset) and a run goes up to 10,000
# phones; the script rests before it needs the Mac's ports again (chapter
# 4). In the VM, the server runs on CPUs 0 to 3 and the load tool on CPUs 4
# to 7 (taskset), and a run goes up to 100,000 phones, from 64 addresses
# where the tool can (127.1.0.x). About 40 minutes on the Mac, an hour in
# the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch15
SLUG=ch15-every-core
PART=${1:-all}
RAW=$RESULTS/raw
SCRATCH=$OUT/$CH
mkdir -p "$RAW" "$SCRATCH"
cd "$CODE"
RUNS=${RUNS:-3}
ONLY=${ONLY:-}
# Four loops (four shards) everywhere: on the VM's 8 CPUs, four for the
# server and four for the load tool.
N=4
case $(uname -s) in
  Darwin)
    [ "$PART" != vm ] || { echo "$CH: the vm part runs inside the lab VM" >&2; exit 1; }
    OS=mac PRE=$CH EPORT=$PORT_ECHO DPORT=$PORT_DB SPORT=2360 TPORT=$PORT_SPARE
    KERNEL=kqueue ACCEPTS="shared hand reuseport"
    SERVE= TOOL= ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PRE=$CH-vm EPORT=$BOX_SERVER_PORT DPORT=$((BOX_SERVER_PORT + 50))
    SPORT=$((BOX_SERVER_PORT + 100)) TPORT=$((BOX_SERVER_PORT + 90))
    KERNEL=epoll ACCEPTS="shared exclusive reuseport hand"
    SERVE="taskset -c 0-3" TOOL="taskset -c 4-7" ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac

busy() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport >= :$BOX_SERVER_PORT and sport < :$((BOX_SERVER_PORT + 200)) )" | grep -q .
  fi
}
PIDS=
cleanup() {
  for p in $PIDS; do kill -9 "$p" 2>/dev/null || true; done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  rm -rf "$SCRATCH"/data-*
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
MELA=$SCRATCH/mela
cp "$CARGO_TARGET_DIR/release/mela" "$MELA"
(cd referees/tokio-echo && nice -n 19 cargo build -q --release -j 2)
TOKIO=$SCRATCH/tokio-echo
cp "$CARGO_TARGET_DIR/release/tokio-echo" "$TOKIO"
if [ $OS = mac ]; then ulimit -n 30000; else ulimit -n 250000; fi

machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores ($(sysctl -n hw.perflevel0.physicalcpu) performance, $(sysctl -n hw.perflevel1.physicalcpu) efficiency), $(($(sysctl -n hw.memsize) / 1073741824)) GiB"
  else
    echo "the lab VM: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs, $(free -g | awk '/^Mem/ {print $2}') GiB"
  fi
}
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  if [ $OS = vm ]; then echo "# the server pinned to CPUs 0-3 (taskset -c 0-3), the load tool to CPUs 4-7 (taskset -c 4-7)"; fi
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
wait_for() {
  i=0
  until grep -q -E "$2" "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 1800 ] || { echo "$CH: no '$2' in $1" >&2; tail -n 5 "$1" >&2; exit 1; }
    sleep 0.1
  done
}
# server LOG ARGS...: a server in the background (pinned in the VM), its
# output in $SCRATCH/LOG.
server() {
  log=$SCRATCH/$1
  shift
  : >"$log"
  $SERVE "$@" >"$log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
}
stop_server() {
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
crash_server() {
  kill -9 "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
# desk ACCEPT [ARGS]: mela desk on N loops; one loop with ACCEPT "one".
desk() {
  a=$1
  shift
  if [ "$a" = one ]; then
    server desk.log "$MELA" desk --port "$EPORT" "$@"
  else
    server desk.log "$MELA" desk --port "$EPORT" --loops $N --accept "$a" "$@"
  fi
  wait_for "$SCRATCH/desk.log" "desk on"
  sleep 0.3
}
tokio() {
  server tokio.log env TOKIO_WORKER_THREADS=$N "$TOKIO" "$TPORT" 1 "$1"
  sleep 0.5
}
# db NAME ARGS...: mela db on a new scratch folder $SCRATCH/data-NAME.
db() {
  DATA=$SCRATCH/data-$1
  shift
  rm -rf "$DATA"
  server db.log "$MELA" db --port "$DPORT" --dir "$DATA" "$@"
  wait_for "$SCRATCH/db.log" "before the first phone|loops: on the line"
}
db_again() {
  server db2.log "$MELA" db --port "$DPORT" --dir "$DATA" "$@"
  wait_for "$SCRATCH/db2.log" "before the first phone|loops: on the line"
}
echoload() { nice -n 5 $TOOL "$MELA" load --echo "$@"; }
dbload() { nice -n 5 $TOOL "$MELA" load --db --port "$DPORT" "$@"; }
# room N: as chapter 11's run.sh: on the Mac, rest 35 s before the ports
# for N more phones would pass 12,000 of its 16,384; in the VM, wait for
# lines left on the servers' ports.
USED=0
room() {
  if [ $OS = vm ]; then
    i=0
    while ss -Htan "( sport >= :$BOX_SERVER_PORT and sport < :$((BOX_SERVER_PORT + 200)) )" | grep -v '^LISTEN' | grep -q . && [ $i -lt 90 ]; do
      sleep 1; i=$((i + 1))
    done
    return 0
  fi
  if [ $((USED + $1)) -gt 12000 ]; then sleep 35; USED=0; fi
  USED=$((USED + $1))
}
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR == 0) {print 0; exit}
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
lowest() { sort -n "$1" | head -n 1; }
highest() { sort -n "$1" | tail -n 1; }
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(lowest "$1") to $(highest "$1"))"
}
tidy() { sed -e "s|$CODE/|code/|g" -e "s|$SCRATCH/|code/lab/out/ch15/|g"; }
want() { [ -z "$ONLY" ] || case " $ONLY " in *" $1 "*) true ;; *) false ;; esac; }
# The cores' report (cores.rs), its last line: a list in brackets, by name.
last_report() { grep 'loops: on the line' "$1" | tail -n 1; }
list() { sed -n "s/.*$2 \[\([^]]*\)\].*/\1/p" "$1" | tail -n 1; }
sum() { echo "$1" | tr -d '%' | awk '{s = 0; for (i = 1; i <= NF; i++) s += $i; print s}'; }
# The report line in which the loops' CPU added up highest: the loops'
# CPU in a busy second.
busiest() {
  grep 'loops: on the line' "$1" | awk '{
    l = $0; sub(/.*CPU \[/, "", l); sub(/\].*/, "", l); gsub(/%/, "", l)
    n = split(l, v, " "); s = 0; for (i = 1; i <= n; i++) s += v[i]
    if (s >= best) {best = s; line = $0}} END {print line}'
}
# From the echo tool's count ($SCRATCH/load.txt).
erate() { sed -n "s/.*count: $1, for .* answered (\([0-9.]*\) a second).*/\1/p" "$SCRATCH/load.txt" | head -n 1; }
ep50() { sed -n "s/.*count: $1: each back in: median \([0-9.]*\) ms.*/\1/p" "$SCRATCH/load.txt" | head -n 1; }
ep99() { sed -n "s/.*count: $1: each back in: .*99th percentile \([0-9.]*\) ms.*/\1/p" "$SCRATCH/load.txt" | head -n 1; }
ecpu() { sed -n "s/.*The server, $1: \([0-9.]*\)% of one core.*/\1/p" "$SCRATCH/load.txt" | head -n 1; }
busyrate() { sed -n 's/.*busy phones: .* answered (\([0-9.]*\) a second).*/\1/p' "$SCRATCH/load.txt"; }
conn_secs() { sed -n 's/.*phones connected, .* all in \([0-9.]*\) s.*/\1/p' "$SCRATCH/load.txt"; }
# From the database tool's count.
rate() { sed -n 's/.* answered (\([0-9.]*\) a second).*/\1/p' "$SCRATCH/load.txt"; }
p50() { sed -n 's/.*each answered in: median \([0-9.]*\) ms.*/\1/p' "$SCRATCH/load.txt"; }
p99() { sed -n 's/.*each answered in: .*99th percentile \([0-9.]*\) ms.*/\1/p' "$SCRATCH/load.txt"; }
tool_cpu() { sed -n 's/.*CPU-seconds in .* (\([0-9.]*\)% of a core).*/\1/p' "$SCRATCH/load.txt"; }
# From the database's own reports, the seconds with queries in them less
# the first and the last: the median writes a sync of every shard (or
# loop), and the resident memory at the end.
db_busy_lines() {
  grep 'phones on the line: [1-9][0-9]*, queries: [1-9]' "$SCRATCH/db.log" | grep -v ' (0 a second)' |
    awk '{k = "one"; if (match($0, /(shard|loop) [0-9]+: phones/)) k = substr($0, RSTART, RLENGTH)
      n[k]++; line[k, n[k]] = $0}
      END {for (k in n) for (i = 2; i < n[k]; i++) print line[k, i]}'
}
per_sync() {
  db_busy_lines | sed -n 's/.*(\([0-9.]*\) writes a sync).*/\1/p' >"$SCRATCH/v"
  median "$SCRATCH/v"
}
one_cpu() {
  db_busy_lines | sed -n "s/.*the loop's CPU: \([0-9.]*\)% of a core.*/\1/p" >"$SCRATCH/v"
  median "$SCRATCH/v"
}
resident() { grep 'resident' "$SCRATCH/db.log" | tail -n 1 | sed -n 's/.*resident \([0-9]*\) KiB.*/\1/p'; }
kernel_task() { top -l 2 -s 1 -pid 0 -stats cpu 2>/dev/null | tail -n 1 | tr -d ' '; }

# --- 15.2 and 15.3: the listener shared four ways. N loops, PHONES phones
# call (64 at a time, the tool's 4 threads), each sends one message and
# waits; the loops' report: calls each loop took, how often its listener
# was lit and how often it found nothing ---
herd_runs() {
  want herd || return 0
  if [ $OS = mac ]; then set -- 10000; else set -- 10000 100000; fi
  { header "mela desk --loops $N --accept HOW; mela load --echo --phones PHONES [--from-ips $BOX_SOURCE_IPS] --threads 4 --every 1000 --for 2 --quiet 1 ($RUNS runs each)" timed
    for phones in "$@"; do
      from=
      [ "$phones" -le 10000 ] || from="--from-ips $BOX_SOURCE_IPS"
      for how in $ACCEPTS; do
        : >"$SCRATCH/wake"; : >"$SCRATCH/empty"; : >"$SCRATCH/conn"; : >"$SCRATCH/most"
        for r in $(seq 1 "$RUNS"); do
          room "$phones"
          desk "$how"
          echoload --port "$EPORT" --phones "$phones" $from --threads 4 --every 1000 --for 2 --quiet 1 >"$SCRATCH/load.txt"
          sleep 1.2
          stop_server
          f=$SCRATCH/desk.log
          taken=$(list "$f" "calls taken"); lit=$(list "$f" "listener lit"); none=$(list "$f" "found nothing")
          given=$(list "$f" "phones given")
          echo "$how, $phones phones, run $r: connected in $(conn_secs) s; phones given to each loop [$given]; calls taken [$taken]; listener lit [$lit]; found nothing [$none]"
          awk -v l="$(sum "$lit")" -v t="$(sum "$taken")" 'BEGIN {printf "%.3f\n", l / t}' >>"$SCRATCH/wake"
          awk -v l="$(sum "$none")" -v t="$(sum "$taken")" 'BEGIN {printf "%.3f\n", l / t}' >>"$SCRATCH/empty"
          echo "$given" | awk -v n="$phones" '{m = 0; for (i = 1; i <= NF; i++) if ($i > m) m = $i; printf "%.1f\n", 100 * m / n}' >>"$SCRATCH/most"
          conn_secs >>"$SCRATCH/conn"
        done
        all_runs "$SCRATCH/conn" "$how, $phones phones, all connected" s
        all_runs "$SCRATCH/wake" "$how, $phones phones, wake-ups of a listener per call taken" ""
        all_runs "$SCRATCH/empty" "$how, $phones phones, wake-ups that found nothing per call taken" ""
        all_runs "$SCRATCH/most" "$how, $phones phones, the busiest loop's share of the phones" "%"
      done
    done
  } >"$RAW/$PRE-herd.txt"
}

# --- 15.3, the Mac: what its SO_REUSEPORT does with four listeners: a
# Python check, with no mela in it ---
mac_reuseport() {
  want herd || return 0
  { header "python3: four sockets with SO_REUSEPORT on 127.0.0.1:$EPORT, 1,000 connections, each accepted at once; then the same on 0.0.0.0 ($(python3 --version))"
    python3 - "$EPORT" <<'EOF2'
import select, socket, sys
port = int(sys.argv[1])
for host in ("127.0.0.1", "0.0.0.0"):
    ls = []
    for k in range(4):
        s = socket.socket()
        s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
        s.bind((host, port))
        s.listen(128)
        s.setblocking(False)
        ls.append(s)
    got = [0, 0, 0, 0]
    for i in range(1000):
        c = socket.create_connection(("127.0.0.1", port))
        r, _, _ = select.select(ls, [], [], 1)
        for s in r:
            k = ls.index(s)
            try:
                a, _ = s.accept()
                got[k] += 1
                a.close()
            except BlockingIOError:
                pass
        c.close()
    print(f"bound to {host}: calls each listener took, in the order bound: {got}")
    for s in ls:
        s.close()
EOF2
  } >"$RAW/$PRE-reuseport.txt"
}

# --- 15.3: how much one more loop gives: busy echo phones against 1, 2, 4
# and 8 loops; on the Mac, also what kernel_task used meanwhile ---
more_runs() {
  want more || return 0
  [ $OS = mac ] || return 0
  { header "mela desk [--loops L --accept hand]; mela load --echo --phones 600 --threads 4 --busy 600 --for 4 --quiet 1 --watch PID; top -l 2 -pid 0 (kernel_task) meanwhile ($RUNS runs each)" timed
    for loops in 1 2 4 8; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/cpu"; : >"$SCRATCH/kt"
      for r in $(seq 1 "$RUNS"); do
        room 600
        if [ $loops = 1 ]; then
          server desk.log "$MELA" desk --port "$EPORT"
        else
          server desk.log "$MELA" desk --port "$EPORT" --loops $loops --accept hand
        fi
        wait_for "$SCRATCH/desk.log" "desk on"
        echoload --port "$EPORT" --phones 600 --threads 4 --busy 600 --for 4 --quiet 1 --watch "$SERVER" >"$SCRATCH/load.txt" &
        L=$!
        sleep 2.5
        kt=$(kernel_task)
        wait "$L"
        stop_server
        echo "$loops loops, run $r: $(erate busy) answers a second; the server's CPU $(ecpu busy)% of a core; kernel_task $kt% meanwhile"
        erate busy >>"$SCRATCH/rate"; ecpu busy >>"$SCRATCH/cpu"; echo "$kt" >>"$SCRATCH/kt"
      done
      all_runs "$SCRATCH/rate" "$loops loops, answers a second" "a second"
      all_runs "$SCRATCH/cpu" "$loops loops, the server's CPU" "% of a core"
      all_runs "$SCRATCH/kt" "$loops loops, kernel_task" "% of a core"
    done
    echo "== kernel_task with nothing running: $(kernel_task)% of a core"
  } >"$RAW/$PRE-more.txt"
}

# --- 15.4 and 15.5: share-nothing loops against Tokio's work stealing.
# Even: 600 phones all busy, no extra work. Uneven: 2,000 phones, N busy
# ones and the rest one message a second, each message fingerprinted
# 2,000 times (--work 2000) ---
steal_runs() {
  want steal || return 0
  if [ $OS = mac ]; then hows="hand shared"; else hows="hand reuseport"; fi
  { header "mela desk --loops $N --accept HOW [--work W] and tokio-echo PORT 1 W with TOKIO_WORKER_THREADS=$N (Tokio 1.54.2); even: mela load --echo --phones 600 --threads 4 --busy 600 --for 5 --quiet 1; uneven: mela load --echo --phones 2000 --threads 4 --busy $N --every 1000 --mixed --for 6 --quiet 1, W = 2000 ($RUNS runs each)" timed
    for who in $hows tokio; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/p99"; : >"$SCRATCH/cpu"
      for r in $(seq 1 "$RUNS"); do
        room 600
        if [ $who = tokio ]; then tokio 0; p=$TPORT; else desk "$who"; p=$EPORT; fi
        echoload --port "$p" --phones 600 --threads 4 --busy 600 --for 5 --quiet 1 --watch "$SERVER" >"$SCRATCH/load.txt"
        stop_server
        echo "even, $who, run $r: $(erate busy) answers a second; median $(ep50 busy) ms, 99th percentile $(ep99 busy) ms; the server's CPU $(ecpu busy)%"
        erate busy >>"$SCRATCH/rate"; ep99 busy >>"$SCRATCH/p99"; ecpu busy >>"$SCRATCH/cpu"
      done
      all_runs "$SCRATCH/rate" "even, $who, answers a second" "a second"
      all_runs "$SCRATCH/p99" "even, $who, 99th percentile" ms
      all_runs "$SCRATCH/cpu" "even, $who, the server's CPU" "% of a core"
    done
    runs=$RUNS
    [ $OS = mac ] || runs=$((RUNS * 3))
    for who in $hows tokio; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/p99"; : >"$SCRATCH/cpu"; : >"$SCRATCH/spread"
      for r in $(seq 1 "$runs"); do
        room 2000
        if [ $who = tokio ]; then tokio 2000; p=$TPORT; else desk "$who" --work 2000; p=$EPORT; fi
        echoload --port "$p" --phones 2000 --threads 4 --busy $N --every 1000 --mixed --for 6 --quiet 1 --watch "$SERVER" >"$SCRATCH/load.txt"
        sleep 1.2
        stop_server
        loops=
        if [ $who != tokio ]; then
          b=$(busiest "$SCRATCH/desk.log")
          loops="; each loop: answers in its busiest second [$(echo "$b" | sed -n 's/.*answers \[\([^]]*\)\].*/\1/p')], CPU [$(echo "$b" | sed -n 's/.*CPU \[\([^]]*\)\].*/\1/p')]"
          # Loops with no busy phone: their CPU under 30%.
          echo "$b" | sed -n 's/.*CPU \[\([^]]*\)\].*/\1/p' | tr -d '%' | awk '{n = 0; for (i = 1; i <= NF; i++) if ($i < 30) n++; print n}' >>"$SCRATCH/spread"
        fi
        echo "uneven, $who, run $r: the $N busy phones $(busyrate) answers a second; the steady phones median $(ep50 steady) ms, 99th percentile $(ep99 steady) ms; the server's CPU $(ecpu steady)%$loops"
        busyrate >>"$SCRATCH/rate"; ep99 steady >>"$SCRATCH/p99"; ecpu steady >>"$SCRATCH/cpu"
      done
      all_runs "$SCRATCH/rate" "uneven, $who, the busy phones' answers a second" "a second"
      all_runs "$SCRATCH/p99" "uneven, $who, the steady phones' 99th percentile" ms
      all_runs "$SCRATCH/cpu" "uneven, $who, the server's CPU" "% of a core"
      [ $who = tokio ] || all_runs "$SCRATCH/spread" "uneven, $who, loops with no busy phone" ""
    done
  } >"$RAW/$PRE-steal.txt"
}

# --- 15.6 to 15.9: the database four ways: one loop (chapter 11's, run
# again), N shards with forwarding, N shards with shard-aware phones, and
# Karan's N loops with one table behind a lock. Group commit; half INSERTs
# and half point SELECTs ---
# db_way WAY [--ports P]: the server for one way.
db_way() {
  w=$1
  shift
  case $w in
    one) db "$w" "$@" ;;
    shards) db "$w" --shards $N "$@" ;;
    aware) db "$w" --shards $N --shard-port "$SPORT" "$@" ;;
    locked) db "$w" --locked $N "$@" ;;
  esac
}
db_row() {
  w=$1 phones=$2 r=$3
  cpu=$(one_cpu)
  if [ "$w" != one ]; then
    b=$(busiest "$SCRATCH/db.log")
    cpu="[$(echo "$b" | sed -n 's/.*CPU \[\([^]]*\)\].*/\1/p')]"
  fi
  more=
  case $w in
    shards|aware) more="; sent to other shards: $(grep 'sent to other shards' "$SCRATCH/db.log" | tail -n "$N" | sed -n 's/.*sent to other shards: \([0-9]*\).*/\1/p' | awk '{s += $1} END {print s}')" ;;
    locked) more="; $(grep "the table's lock" "$SCRATCH/db.log" | tail -n 1 | sed 's/.*; the table/the table/')" ;;
  esac
  echo "$w, $phones phones, run $r: $(rate) queries a second; median $(p50) ms, 99th percentile $(p99) ms; CPU of each loop $cpu; $(per_sync) writes a sync (each shard's or loop's own); resident $(resident) KiB; the load tool's CPU $(tool_cpu)%$more"
}
db_runs() {
  want db || return 0
  if [ $OS = mac ]; then set -- 100 1000 10000; else set -- 100 1000 10000 100000; fi
  # The ladder: each phone one query a second.
  { header "mela db [--shards $N [--shard-port $SPORT] | --locked $N] [--ports 10]; mela load --db --phones N --every 1000 --for 10 --threads 4 [--shard-aware] ($RUNS runs each)" timed
    for phones in "$@"; do
      for w in one shards aware locked; do
        : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/kib"
        ports=1
        [ "$phones" -le 10000 ] || ports=10
        extra=
        [ $w = aware ] && extra=--shard-aware
        for r in $(seq 1 "$RUNS"); do
          room "$phones"
          db_way $w --ports $ports
          dbload --ports $ports --phones "$phones" --every 1000 --for 10 --threads 4 $extra >"$SCRATCH/load.txt"
          sleep 1.2
          stop_server
          grep -e 'refused' -e 'late' "$SCRATCH/load.txt" | sed "s/^/run $r: /"
          db_row $w "$phones" "$r"
          rate >>"$SCRATCH/rate"; p50 >>"$SCRATCH/p50"; p99 >>"$SCRATCH/p99"; resident >>"$SCRATCH/kib"
          rm -rf "$DATA"
        done
        all_runs "$SCRATCH/rate" "ladder, $w, $phones phones, queries a second" "a second"
        all_runs "$SCRATCH/p50" "ladder, $w, $phones phones, median" ms
        all_runs "$SCRATCH/p99" "ladder, $w, $phones phones, 99th percentile" ms
        all_runs "$SCRATCH/kib" "ladder, $w, $phones phones, resident" KiB
      done
    done
  } >"$RAW/$PRE-ladder.txt"
  # As fast as they can: every phone asks again as soon as answered.
  { header "mela db [--shards $N [--shard-port $SPORT] | --locked $N]; mela load --db --phones N --busy N --for 8 --threads 4 [--shard-aware] [--reads 100] ($RUNS runs each)" timed
    for spec in 1000:50 10000:50 1000:100; do
      phones=${spec%:*}; reads=${spec#*:}
      for w in one shards aware locked; do
        : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/sync"; : >"$SCRATCH/tool"
        extra=
        [ $w = aware ] && extra=--shard-aware
        for r in $(seq 1 "$RUNS"); do
          room "$phones"
          db_way $w
          dbload --phones "$phones" --busy "$phones" --for 8 --threads 4 --reads "$reads" $extra >"$SCRATCH/load.txt"
          sleep 1.2
          stop_server
          echo "reads $reads%: $(db_row $w "$phones" "$r")"
          rate >>"$SCRATCH/rate"; p50 >>"$SCRATCH/p50"; p99 >>"$SCRATCH/p99"; per_sync >>"$SCRATCH/sync"; tool_cpu >>"$SCRATCH/tool"
          rm -rf "$DATA"
        done
        all_runs "$SCRATCH/rate" "busy, reads $reads%, $w, $phones phones, queries a second" "a second"
        all_runs "$SCRATCH/p50" "busy, reads $reads%, $w, $phones phones, median" ms
        all_runs "$SCRATCH/p99" "busy, reads $reads%, $w, $phones phones, 99th percentile" ms
        all_runs "$SCRATCH/sync" "busy, reads $reads%, $w, $phones phones, writes a sync" ""
        all_runs "$SCRATCH/tool" "busy, reads $reads%, $w, $phones phones, the load tool's CPU" "% of a core"
      done
    done
  } >"$RAW/$PRE-busy.txt"
}

# --- 15.6, the lab VM only: like for like with chapter 14's Netty. mela's
# desk on N loops and Netty's echo server with N worker loops (and its one
# boss loop), both on CPUs 0-3; chapter 14's crowd: 100,000 phones from 64
# addresses, 10 s steady, 10 s with 10,000 busy. Then the system calls a
# message costs each, from a shorter run under sudo strace -f -c ---
NETTY=${NETTY:-4.2.22.Final}
NETTY_DIR=${NETTY_DIR:-$HOME/netty}
netty_cp() { echo "$(ls "$NETTY_DIR/$NETTY"/*.jar | tr '\n' ':')$SCRATCH/netty"; }
like_server() {
  case $1 in
    desk1) server like.log "$MELA" desk --port "$EPORT" ;;
    hand|reuseport) server like.log "$MELA" desk --port "$EPORT" --loops $N --accept "$1" ;;
    short) server like.log "$MELA" desk --port "$EPORT" --loops $N --accept hand --short-reads ;;
    netty) server like.log java --enable-native-access=ALL-UNNAMED -cp "$(netty_cp)" NettyEcho epoll "$EPORT" 1 $N ;;
  esac
  wait_for "$SCRATCH/like.log" "desk on|listening on"
  sleep 1
}
field() { grep -e "$2" "$1" | head -n 1 | sed -n "$3"; }
like_runs() {
  want like || return 0
  [ $OS = vm ] || return 0
  [ -d "$NETTY_DIR/$NETTY" ] || { echo "$CH: no Netty jars: the lab script's netty part" >&2; return 0; }
  mkdir -p "$SCRATCH/netty"
  nice -n 19 javac -nowarn -Xlint:-deprecation -d "$SCRATCH/netty" -cp "$(netty_cp)" referees/netty-echo/NettyEcho.java 2>/dev/null
  { header "mela desk --loops $N --accept hand|reuseport [--short-reads], and java ... NettyEcho epoll PORT 1 $N (Netty $NETTY: one boss loop, $N worker loops), each on CPUs 0-3; mela load --echo --phones 100000 --from-ips $BOX_SOURCE_IPS --every 10000 --busy 10000 --for 10 --threads 4 --watch PID on CPUs 4-7 ($((RUNS + 2)) runs each)" timed
    for name in hand reuseport short netty; do
      for m in kib steady_p50 steady_p99 busy_rate busy_p50 busy_p99 busy_cpu; do : >"$SCRATCH/$m"; done
      for r in $(seq 1 $((RUNS + 2))); do
        room 100000
        like_server $name
        echoload --port "$EPORT" --phones 100000 --from-ips "$BOX_SOURCE_IPS" --every 10000 --busy 10000 \
          --for 10 --threads 4 --watch "$SERVER" >"$SCRATCH/load.txt"
        stop_server
        sed "s/^/$name, run $r: /" "$SCRATCH/load.txt"
        f=$SCRATCH/load.txt
        field "$f" 'bytes a phone' 's/.*: \([0-9-]*\) bytes a phone.*/\1/p' >>"$SCRATCH/kib"
        field "$f" 'steady: each back' 's/.*median \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/steady_p50"
        field "$f" 'steady: each back' 's/.*99th percentile \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/steady_p99"
        field "$f" 'count: busy, for' 's/.*answered (\([0-9.]*\) a second).*/\1/p' >>"$SCRATCH/busy_rate"
        field "$f" 'busy: each back' 's/.*median \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/busy_p50"
        field "$f" 'busy: each back' 's/.*99th percentile \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/busy_p99"
        field "$f" 'server, busy' 's/.*busy: \([0-9.]*\)% of one core.*/\1/p' >>"$SCRATCH/busy_cpu"
      done
      all_runs "$SCRATCH/kib" "$name: the server's own memory a quiet phone" bytes
      all_runs "$SCRATCH/steady_p50" "$name: steady, each back in, median" ms
      all_runs "$SCRATCH/steady_p99" "$name: steady, each back in, 99th percentile" ms
      all_runs "$SCRATCH/busy_rate" "$name: busy, 10000 phones, messages a second" "a second"
      all_runs "$SCRATCH/busy_p50" "$name: busy, each back in, median" ms
      all_runs "$SCRATCH/busy_p99" "$name: busy, each back in, 99th percentile" ms
      all_runs "$SCRATCH/busy_cpu" "$name: busy, the server's CPU" "% of one core"
    done
  } >"$RAW/$PRE-like.txt"
  # The calls: 5,000 phones from 8 addresses, all busy for 5 s, the server
  # under strace -f -c (strace slows every call; the counts, not the
  # times, are what this run is for).
  { header "SERVER on CPUs 0-3; sudo strace -f -c -p PID while mela load --echo --phones 5000 --from-ips 8 --every 1000 --busy 5000 --for 5 --threads 4 (one run each; strace slows the server, so only the counts are used)"
    for name in desk1 hand short netty; do
      room 5000
      like_server $name
      sudo strace -f -c -p "$SERVER" -o "$SCRATCH/calls.txt" 2>/dev/null &
      T=$!
      sleep 2
      echoload --port "$EPORT" --phones 5000 --from-ips 8 --every 1000 --busy 5000 --for 5 --threads 4 >"$SCRATCH/load.txt"
      sudo kill -INT $T 2>/dev/null || true
      wait $T 2>/dev/null || true
      stop_server
      msgs=$(grep -o '[0-9]* answered' "$SCRATCH/load.txt" | awk '{s += $1} END {print s + 0}')
      echo "== $name: $msgs messages answered in all (the first ones, steady and busy)"
      grep -E ' (read|write|recvfrom|sendto|readv|writev|epoll_pwait|epoll_wait|epoll_pwait2|epoll_ctl|accept4|futex|eventfd2|total)$' "$SCRATCH/calls.txt" |
        awk -v m="$msgs" '{c = $4; e = (NF == 6) ? $5 : 0
          printf "%-12s %10s calls, %.3f a message; %s of them errors (for read: not now)\n", $NF, c, c / m, e}'
    done
  } >"$RAW/$PRE-like-calls.txt"
}

# --- 15.7: psql against four shards: eight notices, each read back, a
# range and a count; then what each shard sent on and answered for others ---
psql_run() {
  want psql || return 0
  if [ $OS = mac ]; then
    PSQL=$(_lab clients)/clients/pg/bin/psql
    [ -x "$PSQL" ] || PSQL=psql
  else
    PSQL=psql
  fi
  command -v "$PSQL" >/dev/null 2>&1 || [ -x "$PSQL" ] || return 0
  db psql --shards $N
  P="$PSQL -h 127.0.0.1 -p $DPORT -U khoya -d desk"
  { header "mela db --shards $N; $($PSQL --version) against it"
    q=""
    for i in 1 2 3 4 5 6 7 8; do q="$q INSERT INTO notices VALUES ($i, 'Notice $i');"; done
    echo "== psql -c \"INSERT ... (ids 1 to 8)\""
    $P -q -c "$q" 2>&1
    for s in "SELECT * FROM notices WHERE id = 5" "SELECT * FROM notices WHERE id BETWEEN 3 AND 6" \
      "SELECT count(*) FROM notices"; do
      echo "== psql -c \"$s\""
      $P -c "$s" 2>&1
    done
    sleep 1.2
    echo "== the server's last report from each shard"
    for k in $(seq 0 $((N - 1))); do
      grep "shard $k: phones" "$SCRATCH/db.log" | tail -n 1 | sed 's/.*: shard/shard/' | sed 's/phones on the line.*writes: \([0-9]*\) .*; sent/writes: \1; sent/'
    done
  } >"$RAW/$PRE-psql.txt"
  stop_server
  rm -rf "$DATA"
}

# --- 15.10: the crash, per shard. 1,000 phones, each one INSERT every
# 100 ms, kill -9 after 10 s; [mela powercut on each shard's folder;]
# restart; every acknowledged insert must be there, and each shard's log
# must hold its own ids only ---
crash_runs() {
  want crash || return 0
  n=$((RUNS < 3 ? RUNS : 3))
  { header "mela db --shards $N --witness; mela load --db --phones 1000 --every 100 --for 15 --reads 0 --acked FILE; kill -9 after 10 s; [mela powercut --dir DIR/shard-k for each k;] mela db --shards $N again; mela load --db --check FILE ($n runs each)"
    for how in kill powercut; do
      for r in $(seq 1 "$n"); do
        room 1000
        db crash --shards $N --witness
        rm -f "$SCRATCH/acked"
        dbload --phones 1000 --every 100 --for 15 --reads 0 --acked "$SCRATCH/acked" >"$SCRATCH/load.txt" 2>&1 &
        LOADER=$!
        sleep 12.5
        crash_server
        wait "$LOADER" || true
        echo "== $how, run $r"
        grep 'inserts acknowledged' "$SCRATCH/load.txt" | sed 's/, their ids in .*//'
        if [ "$how" = powercut ]; then
          for k in $(seq 0 $((N - 1))); do "$MELA" powercut --dir "$DATA/shard-$k"; done
        fi
        db_again --shards $N
        grep 'shard [0-9]*: store in' "$SCRATCH/db2.log" | sort | tidy
        "$MELA" load --db --port "$DPORT" --check "$SCRATCH/acked"
        stop_server
        rm -rf "$DATA"
      done
    done
  } >"$RAW/$PRE-crash.txt"
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  want test && { header "cargo test -q --lib (cores, mailbox, shards, locked, db) (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- cores:: mailbox:: shards:: locked:: db:: sys::connect 2>/dev/null |
      grep -E '^test (cores::|mailbox::|shards::|locked::|db::|sys::|result)'
  } >"$RAW/$PRE-test.txt"
  herd_runs
  mac_reuseport
  more_runs
  steal_runs
  psql_run
  db_runs
  crash_runs
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  want version && { header "mela --version; nproc; uname -r"; "$MELA" --version; nproc; uname -r; } >"$RAW/$PRE-version.txt"
  want test && { header "cargo test -q --lib (cores, mailbox, shards, locked, db, sys::connect) (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- cores:: mailbox:: shards:: locked:: db:: sys::connect 2>/dev/null |
      grep -E '^test (cores::|mailbox::|shards::|locked::|db::|sys::|result)'
  } >"$RAW/$PRE-test.txt"
  herd_runs
  steal_runs
  like_runs
  psql_run
  db_runs
  crash_runs
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.15\.0$' "$RAW/$PRE-version.txt"
  grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
  [ "$(grep -c 'lost: 0;' "$RAW/$PRE-crash.txt")" -ge 2 ]
  ! grep -q 'belong to another shard: [1-9]' "$RAW/$PRE-crash.txt"
  ! grep -q ' [1-9][0-9]* refused' "$RAW/$PRE-ladder.txt"
  # Four listeners and one port: hand gives each loop the same share.
  grep -q 'hand, 10000 phones, run 1: .*phones given to each loop \[2500 2500 2500 2500\]' "$RAW/$PRE-herd.txt"
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  # The Mac's SO_REUSEPORT gives every call to one listener.
  grep -q 'bound to 127.0.0.1: .*\[0, 0, 0, 1000\]' "$RAW/$CH-reuseport.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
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
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
