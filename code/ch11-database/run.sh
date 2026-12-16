#!/bin/sh
# Chapter 11, "A tiny database server, the ScyllaDB way": reruns every run
# the chapter quotes, each into results/raw/ch11-NAME.txt (the lab VM's into
# results/raw/ch11-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch11-database/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=crash)
#   sh code/ch11-database/run.sh mac    the Mac only
#   sh code/ch11-database/run.sh vm     inside the lab VM (the Mac part runs
#                                       it there with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs; starts mela
# db on 127.0.0.1 (the Mac: port 2354; the VM: 10000 and up) and stops it,
# even when a step fails (the trap). Every data folder is a scratch folder
# under code/lab/out/ch11, deleted at the end. On the Mac, PostgreSQL runs
# only if Homebrew's `postgres` is there, as yourself, in a new scratch
# data folder (never an existing one), on port 2390, and is stopped and
# deleted after. The Mac's runs with 10,000 phones each leave 10,000 of its
# ports waiting for 30 s (chapter 4); the script rests before it needs
# them again. About 30 minutes on the Mac.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch11
SLUG=ch11-database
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
    OS=mac PORT=$PORT_DB PRE=$CH PG_PORT=$PORT_SPARE ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT PRE=$CH-vm PG_PORT=5432 ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac

busy() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport >= :$PORT and sport < :$((PORT + 100)) )" | grep -q .
  fi
}
PIDS=
PGDATA_SCRATCH=
cleanup() {
  for p in $PIDS; do
    kill -9 "$p" 2>/dev/null || true
  done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  if [ -n "$PGDATA_SCRATCH" ] && [ -d "$PGDATA_SCRATCH" ]; then
    pg_ctl -D "$PGDATA_SCRATCH" stop -m immediate >/dev/null 2>&1 || true
    # In the VM only: backends a dead postmaster left behind (pg_wall).
    [ $OS = mac ] || pkill -9 -u "$(id -u)" -x postgres || true
    rm -rf "$PGDATA_SCRATCH"
  fi
  rm -rf "$SCRATCH"/data-*
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a server port is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
MELA=$CARGO_TARGET_DIR/release/mela
if [ $OS = mac ]; then
  PSQL=$(_lab clients)/clients/pg/bin/psql
  [ -x "$PSQL" ] || PSQL=psql
else
  PSQL=psql
  # Ubuntu keeps PostgreSQL's server programs out of PATH (the lab's
  # postgresql part installs them).
  PGBIN=$(ls -d /usr/lib/postgresql/*/bin 2>/dev/null | sort -V | tail -n 1)
  [ -z "$PGBIN" ] || PATH=$PGBIN:$PATH
fi
machine() {
  if [ $OS = mac ]; then
    echo "the Mac: macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.ncpu) cores, $(($(sysctl -n hw.memsize) / 1073741824)) GiB"
  else
    echo "the lab VM: $(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs, $(free -g | awk '/^Mem/ {print $2}') GiB"
  fi
}
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
wait_for() {
  i=0
  until grep -q "$2" "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 1800 ] || { echo "$CH: no '$2' in $1" >&2; tail -n 5 "$1" >&2; exit 1; }
    sleep 0.1
  done
}
# db NAME ARGS...: mela db in the background on a new scratch data folder
# $SCRATCH/data-NAME (emptied first), its log in $SCRATCH/server.log.
db() {
  DATA=$SCRATCH/data-$1
  shift
  rm -rf "$DATA"
  : >"$SCRATCH/server.log"
  "$MELA" db --port "$PORT" --dir "$DATA" "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server.log" "before the first phone"
}
# The same folder again, after a crash: keep what is there.
db_again() {
  "$MELA" db --port "$PORT" --dir "$DATA" "$@" >"$SCRATCH/server2.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
  wait_for "$SCRATCH/server2.log" "before the first phone"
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
load() { nice -n 5 "$MELA" load --db --port "$PORT" "$@"; }
# room N: before N new connections on the Mac, rest 35 s if the runs since
# the last rest would take more than 12,000 of the Mac's 16,384 ports for a
# phone's own end (each waits 30 s after its call, chapter 4).
USED=0
room() {
  if [ $OS = vm ]; then
    # In the VM a phone may be given one of the servers' ports (10000 to
    # 10009, or PostgreSQL's 5432) as its own; its line waits there for a
    # minute after it closes, and a server cannot listen on that port
    # until it is gone.
    i=0
    while ss -Htan "( ( sport >= :$PORT and sport < :$((PORT + 10)) ) or sport = :$PG_PORT )" | grep -v '^LISTEN' | grep -q . && [ $i -lt 90 ]; do
      sleep 1; i=$((i + 1))
    done
    return 0
  fi
  if [ $((USED + $1)) -gt 12000 ]; then sleep 35; USED=0; fi
  USED=$((USED + $1))
}
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
lowest() { sort -n "$1" | head -n 1; }
highest() { sort -n "$1" | tail -n 1; }
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(lowest "$1") to $(highest "$1"))"
}
tidy() { sed -e "s|$CODE/|code/|g" -e "s|$SCRATCH/|code/lab/out/ch11/|g" -e "s/from 127\.0\.0\.1:[0-9][0-9]*/from 127.0.0.1:PORT/g"; }
if [ $OS = mac ]; then ulimit -n 30000; else ulimit -n 250000; fi
# ONLY="psql store" runs only those steps.
want() { [ -z "$ONLY" ] || case " $ONLY " in *" $1 "*) true ;; *) false ;; esac; }

# From Chetan's count ($SCRATCH/load.txt): the rate, the median and the
# 99th percentile (ms), the tool's CPU (% of a core).
rate() { sed -n 's/.* answered (\([0-9.]*\) a second).*/\1/p' "$SCRATCH/load.txt"; }
p50() { sed -n 's/.*each answered in: median \([0-9.]*\) ms.*/\1/p' "$SCRATCH/load.txt"; }
p99() { sed -n 's/.*each answered in: .*99th percentile \([0-9.]*\) ms.*/\1/p' "$SCRATCH/load.txt"; }
tool_cpu() { sed -n 's/.*CPU-seconds in .* (\([0-9.]*\)% of a core).*/\1/p' "$SCRATCH/load.txt"; }
# From the server's reports, the seconds with queries in them, less the
# first and the last (a part second each): the median writes a sync and
# the median CPU of the loop; and the KiB a phone costs, from the report
# while the phones sat quiet and the line before the first phone.
busy_lines() {
  grep "phones on the line: $1, queries: [1-9]" "$SCRATCH/server.log" |
    grep -v ' (0 a second)' | sed '1d;$d'
}
per_sync() {
  busy_lines "$1" | sed -n 's/.*(\([0-9.]*\) writes a sync).*/\1/p' >"$SCRATCH/v"
  [ -s "$SCRATCH/v" ] && median "$SCRATCH/v" || echo 0
}
loop_cpu() {
  busy_lines "$1" | sed -n "s/.*the loop's CPU: \([0-9.]*\)% of a core.*/\1/p" >"$SCRATCH/v"
  [ -s "$SCRATCH/v" ] && median "$SCRATCH/v" || echo 0
}
kib_a_phone() {
  before=$(sed -n 's/.*resident \([0-9]*\) KiB before the first phone.*/\1/p' "$SCRATCH/server.log")
  quiet=$(grep "phones on the line: $1, queries: 0 " "$SCRATCH/server.log" | tail -n 1 |
    sed -n 's/.*resident \([0-9]*\) KiB.*/\1/p')
  awk -v a="$quiet" -v b="$before" -v n="$1" 'BEGIN {printf "%.2f\n", (a - b) / n}'
}
cpu_of() {
  if [ $OS = mac ]; then
    ps -o time= -p "$1" | awk -F: '{printf "%.2f\n", $1 * 60 + $2}'
  else
    awk '{printf "%.2f\n", ($14 + $15) / 100}' "/proc/$1/stat"
  fi
}

# --- 11.2: psql against mela db: the sentences mela reads, and the ones
# it refuses; and one session in slow motion (the startup, the bytes) ---
psql_runs() {
  want psql || return 0
  db psql
  P="$PSQL -h 127.0.0.1 -p $PORT -U khoya -d desk"
  { header "mela db; $($PSQL --version) against it"
    for q in "INSERT INTO notices VALUES (1, 'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.')" \
      "INSERT INTO notices VALUES (2, 'Boy, 8 years, blue shirt, near pontoon bridge 2.'); INSERT INTO notices VALUES (3, 'Old man, white kurta, hearing aid, ghat 5.')" \
      "SELECT * FROM notices WHERE id = 1" \
      "SELECT * FROM notices WHERE id BETWEEN 1 AND 3" \
      "DELETE FROM notices WHERE id = 2" \
      "SELECT * FROM notices WHERE id = 2" \
      "SELECT count(*) FROM notices" \
      "UPDATE notices SET notice = 'found' WHERE id = 1" \
      "SELECT * FROM pg_class" \
      "SELECT * FROM notices WHERE id = 'one'"; do
      echo "== psql -c \"$q\""
      $P -c "$q" 2>&1 || true
    done
    echo "== echo '\\d' | psql"
    echo '\d' | $P 2>&1 || true
  } | tidy >"$RAW/$PRE-psql.txt"
  stop_server
  db show --show
  { header "mela db --show; an SSLRequest by hand (python3), then one psql session: -c \"INSERT INTO notices VALUES (1, '...')\" -c \"SELECT * FROM notices WHERE id = 1\" (slow motion)"
    python3 - "$PORT" <<'EOF2'
import socket, struct, sys
s = socket.create_connection(("127.0.0.1", int(sys.argv[1])))
ask = struct.pack("!ii", 8, 80877103)
s.sendall(ask)
print("SSLRequest sent:", ask.hex(" "), "; the answer:", s.recv(1))
EOF2
    sleep 0.2
    $P -c "INSERT INTO notices VALUES (1, 'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.')" \
      -c "SELECT * FROM notices WHERE id = 1" 2>&1
    sleep 0.3
    echo "== the server's log"
    grep -v -e 'loop: ' -e 'phones on the line' "$SCRATCH/server.log" | tidy
  } >"$RAW/$PRE-wire.txt"
  stop_server
  { header "cargo test -q --lib (db, pgwire, sql, store) (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- db:: pgwire:: sql:: store:: 2>/dev/null |
      grep -E '^test (db::|pgwire::|sql::|store::|result)'
  } >"$RAW/$PRE-test.txt"
}

# --- 11.4 to 11.7: the store in slow motion: a memtable of 1 KiB, so 40
# notices make three SSTables; a delete leaves a tombstone; the reads ---
store_run() {
  want store || return 0
  db store --memtable-kib 1 --compact-at 3 --show
  P="$PSQL -h 127.0.0.1 -p $PORT -U khoya -d desk"
  q=""
  for i in $(seq 1 40); do
    q="$q INSERT INTO notices VALUES ($i, 'Notice $i: a lost bag, a found child, a pilgrim asking at ghat $((i % 9 + 1)).');"
  done
  { header "mela db --memtable-kib 1 --compact-at 3 --show; 40 INSERTs in one psql -c; then a DELETE and three SELECTs"
    $P -q -c "$q"
    sleep 0.5
    for s in "DELETE FROM notices WHERE id = 3" "SELECT * FROM notices WHERE id = 3" \
      "SELECT * FROM notices WHERE id = 5" "SELECT * FROM notices WHERE id = 40" "SELECT count(*) FROM notices"; do
      echo "== psql -c \"$s\""
      $P -c "$s"
    done
    sleep 0.5
    echo "== the files"
    (cd "$DATA" && ls -l | awk 'NR > 1 {print $5, $9}')
    echo "== the server's log (the store's lines)"
    grep -e 'store:' "$SCRATCH/server.log" | tidy
  } >"$RAW/$PRE-store.txt"
  stop_server
}

# --- 11.3: the commit log three ways: each write synced alone, group
# commit, periodic; full sync (F_FULLFSYNC on the Mac) and plain fsync;
# 100 phones asking again as soon as answered, inserts only, 5 s ---
commit_runs() {
  want commit || return 0
  { header "mela db --commit MODE [--sync plain]; mela load --db --phones 100 --busy 100 --reads 0 --for 5 ($RUNS runs each)" timed
    # --sync plain differs only on the Mac (fsync without F_FULLFSYNC).
    specs="each:full group:full periodic:full"
    [ $OS = vm ] || specs="$specs each:plain group:plain"
    for spec in $specs; do
      mode=${spec%:*}; how=${spec#*:}
      : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/sync"
      for r in $(seq 1 "$RUNS"); do
        room 100
        db commit --commit "$mode" --sync "$how"
        load --phones 100 --busy 100 --reads 0 --for 5 >"$SCRATCH/load.txt"
        sleep 1.2
        stop_server
        echo "$mode, sync $how, run $r: $(rate) inserts a second; median $(p50) ms, 99th percentile $(p99) ms; $(per_sync 100) writes a sync"
        rate >>"$SCRATCH/rate"; p50 >>"$SCRATCH/p50"; p99 >>"$SCRATCH/p99"; per_sync 100 >>"$SCRATCH/sync"
      done
      all_runs "$SCRATCH/rate" "$mode, sync $how, inserts a second" "a second"
      all_runs "$SCRATCH/p50" "$mode, sync $how, median" ms
      all_runs "$SCRATCH/p99" "$mode, sync $how, 99th percentile" ms
      all_runs "$SCRATCH/sync" "$mode, sync $how, writes a sync" ""
    done
  } >"$RAW/$PRE-commit.txt"
}

# --- 11.8: the crash: 1,000 phones, each one INSERT every 100 ms (10,000
# a second offered), the server killed with kill -9 after 10 s; restart,
# and count the acknowledged inserts that are not there. Then the same
# with the commit log cut back to its last sync (mela powercut), the
# stand-in for a power cut ---
crash_runs() {
  want crash || return 0
  n=$((RUNS < 3 ? RUNS : 3))
  { header "mela db --commit MODE --witness; mela load --db --phones 1000 --every 100 --for 15 --acked FILE; kill -9 after 10 s; [mela powercut;] mela db again; mela load --db --check FILE ($n runs each)"
    for spec in group:kill periodic:kill group:powercut periodic:powercut; do
      mode=${spec%:*}; how=${spec#*:}
      for r in $(seq 1 "$n"); do
        room 1000
        db crash --commit "$mode" --witness
        rm -f "$SCRATCH/acked"
        load --phones 1000 --every 100 --for 15 --acked "$SCRATCH/acked" >"$SCRATCH/load.txt" 2>&1 &
        LOADER=$!
        sleep 12.5
        crash_server
        wait "$LOADER" || true
        echo "== $mode, $how, run $r"
        grep 'inserts acknowledged' "$SCRATCH/load.txt" | sed 's/, their ids in .*//'
        if [ "$how" = powercut ]; then "$MELA" powercut --dir "$DATA"; fi
        db_again --commit "$mode"
        grep 'store:' "$SCRATCH/server2.log" | tidy
        "$MELA" load --db --port "$PORT" --check "$SCRATCH/acked"
        stop_server
      done
    done
  } >"$RAW/$PRE-crash.txt"
}

# --- 11.9: the ladder: N phones on the line, each one query a second, half
# INSERTs and half point SELECTs, 10 s, group commit ---
ladder_runs() {
  want ladder || return 0
  if [ $OS = mac ]; then set -- 100 1000 10000; threads=1; else set -- 100 1000 10000 100000; threads=4; fi
  { header "mela db [--ports 10]; mela load --db --phones N --every 1000 --for 10 --threads $threads ($RUNS runs each)" timed
    for phones in "$@"; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/sync"
      : >"$SCRATCH/cpu"; : >"$SCRATCH/kib"; : >"$SCRATCH/tool"
      ports=1
      [ "$phones" -le 10000 ] || ports=10
      for r in $(seq 1 "$RUNS"); do
        room "$phones"
        db ladder --ports $ports
        load --ports $ports --phones "$phones" --every 1000 --for 10 --threads $threads >"$SCRATCH/load.txt"
        sleep 1.2
        stop_server
        grep -e 'refused' -e 'late' "$SCRATCH/load.txt" | sed "s/^/run $r: /"
        echo "$phones phones, run $r: $(rate) queries a second; median $(p50) ms, 99th percentile $(p99) ms; $(per_sync "$phones") writes a sync; the loop's CPU $(loop_cpu "$phones")%; $(kib_a_phone "$phones") KiB a phone; the load tool's CPU $(tool_cpu)%"
        rate >>"$SCRATCH/rate"; p50 >>"$SCRATCH/p50"; p99 >>"$SCRATCH/p99"; per_sync "$phones" >>"$SCRATCH/sync"
        loop_cpu "$phones" >>"$SCRATCH/cpu"; kib_a_phone "$phones" >>"$SCRATCH/kib"; tool_cpu >>"$SCRATCH/tool"
      done
      all_runs "$SCRATCH/rate" "$phones phones, queries a second" "a second"
      all_runs "$SCRATCH/p50" "$phones phones, median" ms
      all_runs "$SCRATCH/p99" "$phones phones, 99th percentile" ms
      all_runs "$SCRATCH/sync" "$phones phones, writes a sync" ""
      all_runs "$SCRATCH/cpu" "$phones phones, the loop's CPU" "% of a core"
      all_runs "$SCRATCH/kib" "$phones phones, memory a phone" KiB
      all_runs "$SCRATCH/tool" "$phones phones, the load tool's CPU" "% of a core"
    done
  } >"$RAW/$PRE-ladder.txt"
}

# --- 11.9: where one loop is full: N phones asking again as soon as
# answered, half INSERTs and half point SELECTs, 8 s; the load tool with 4
# threads (its own loop each) so that it is not the one that is full ---
busy_runs() {
  want busy || return 0
  if [ $OS = mac ]; then set -- 100 1000 10000; else set -- 100 1000 10000 100000; fi
  { header "mela db [--ports 10]; mela load --db --phones N --busy N --for 8 --threads 4 ($RUNS runs each)" timed
    for phones in "$@"; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/cpu"; : >"$SCRATCH/tool"; : >"$SCRATCH/sync"
      ports=1
      [ "$phones" -le 10000 ] || ports=10
      for r in $(seq 1 "$RUNS"); do
        room "$phones"
        db busy --ports $ports
        load --ports $ports --phones "$phones" --busy "$phones" --for 8 --threads 4 >"$SCRATCH/load.txt"
        sleep 1.2
        stop_server
        echo "$phones busy phones, run $r: $(rate) queries a second; median $(p50) ms, 99th percentile $(p99) ms; $(per_sync "$phones") writes a sync; the loop's CPU $(loop_cpu "$phones")%; the load tool's CPU $(tool_cpu)% (4 threads)"
        rate >>"$SCRATCH/rate"; p50 >>"$SCRATCH/p50"; p99 >>"$SCRATCH/p99"; loop_cpu "$phones" >>"$SCRATCH/cpu"
        tool_cpu >>"$SCRATCH/tool"; per_sync "$phones" >>"$SCRATCH/sync"
      done
      all_runs "$SCRATCH/rate" "$phones busy phones, queries a second" "a second"
      all_runs "$SCRATCH/p50" "$phones busy phones, median" ms
      all_runs "$SCRATCH/p99" "$phones busy phones, 99th percentile" ms
      all_runs "$SCRATCH/sync" "$phones busy phones, writes a sync" ""
      all_runs "$SCRATCH/cpu" "$phones busy phones, the loop's CPU" "% of a core"
      all_runs "$SCRATCH/tool" "$phones busy phones, the load tool's CPU" "% of a core"
    done
    if [ $OS = mac ]; then
      # Where the loop's time goes with 10,000 busy phones: sample(1), 2 s.
      room 10000
      db busy
      load --phones 10000 --busy 10000 --for 8 --threads 4 >"$SCRATCH/load.txt" &
      LOADER=$!
      sleep 4.5
      sample "$SERVER" 2 -file "$SCRATCH/sample.txt" >/dev/null 2>&1
      wait "$LOADER"
      stop_server
      total=$(awk '/Call graph:/ {getline; print $1; exit}' "$SCRATCH/sample.txt")
      send=$(grep -E '^[ +!:|]*[0-9]+ __sendto ' "$SCRATCH/sample.txt" | awk '{for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+$/) {s += $i; break}} END {print s + 0}')
      recv=$(grep -E '^[ +!:|]*[0-9]+ __recvfrom ' "$SCRATCH/sample.txt" | awk '{for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+$/) {s += $i; break}} END {print s + 0}')
      kq=$(grep -E '^[ +!:|]*[0-9]+ kevent' "$SCRATCH/sample.txt" | awk '{for (i = 1; i <= NF; i++) if ($i ~ /^[0-9]+$/) {s += $i; break}} END {print s + 0}')
      echo "== sample $SERVER 2 (macOS sample(1)) with 10,000 busy phones: the loop's thread, $total samples; in sendto (the replies) $send; in recvfrom (the queries) $recv; in kevent (waiting) $kq"
      grep 'answered' "$SCRATCH/load.txt"
    fi
  } >"$RAW/$PRE-busy.txt"
}

# --- 11.9, a second opinion: pgbench (PostgreSQL's own load tool) against
# mela db, 100 clients, INSERTs only, its simple query protocol ---
pgbench_run() {
  want pgbench || return 0
  command -v pgbench >/dev/null || return 0
  printf '\\set id random(1, 1000000)\nINSERT INTO notices VALUES (:id, '"'"'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.'"'"');\n' >"$SCRATCH/insert.sql"
  { header "mela db; pgbench -h 127.0.0.1 -p $PORT -U khoya -n -M simple -f insert.sql -c 100 -j 4 -T 5 desk ($(pgbench --version)); insert.sql:" timed
    cat "$SCRATCH/insert.sql"
    room 100
    db pgbench
    pgbench -h 127.0.0.1 -p "$PORT" -U khoya -n -M simple -f "$SCRATCH/insert.sql" -c 100 -j 4 -T 5 desk 2>&1 |
      grep -v -e '^transaction type' -e '^pgbench ('
    sleep 1.2
    stop_server
    echo "== the server's reports"
    grep 'phones on the line: 100, ' "$SCRATCH/server.log" | tidy
  } >"$RAW/$PRE-pgbench.txt"
}

# --- 11.10, in the VM: 10,000 phones against PostgreSQL, once. Every second
# while they connect: the processes and the memory the VM has left; then the
# kernel's own lines about memory (dmesg), if it ran out ---
pg_wall() {
  # The VM's kernel log, emptied, so that what follows is this run's.
  sudo dmesg -C
  $P -d desk -q -c "TRUNCATE notices"
  echo "== 10,000 phones, 64 opening at a time, once; every second: processes under the postmaster, memory available (free -m)"
  load --port "$PG_PORT" --phones 10000 --every 1000 --for 10 --pace 64 >"$SCRATCH/load.txt" 2>&1 &
  LOADER=$!
  t=0
  while kill -0 "$LOADER" 2>/dev/null && [ $t -lt 200 ]; do
    echo "$t s: $(pgrep -P "$PG" 2>/dev/null | wc -l) processes; $(free -m | awk '/^Mem/ {print $7}') MiB available"
    sleep 1; t=$((t + 1))
  done
  wait "$LOADER" || true
  sed 's/^/10000 phones: /' "$SCRATCH/load.txt"
  echo "== the kernel's lines about memory since the 10,000 began (sudo dmesg)"
  sudo dmesg | grep 'Out of memory: Killed process' | sed 's/^\[ *[0-9.]*\] //' | cut -c 1-120 | head -n 3
  sudo dmesg | grep 'buffer overrun' | sed 's/^\[ *[0-9.]*\] //' | head -n 1
  echo "postmaster still running: $(kill -0 "$PG" 2>/dev/null && echo yes || echo no)"
  echo "processes named postgres left running with parent 1 (no postmaster): $(ps -eo ppid=,comm= | awk '$1 == 1 && $2 == "postgres"' | wc -l)"
  echo "memory: $(free -m | awk '/^Mem/ {print $3 " MiB used, " $7 " MiB available"}')"
}

# --- 11.10: PostgreSQL, a process for every connection: the same ladder ---
pg_ladder() {
  want pg || return 0
  if [ $OS = mac ]; then
    command -v postgres >/dev/null || return 0
    set -- 100 1000
    max=1100
  else
    # 10,000 is tried once, at the end (pg_wall): it may not fit.
    set -- 100 1000
    max=10100
  fi
  room 0
  PGDATA_SCRATCH=$(mktemp -d "${TMPDIR:-/tmp}/ch11-pg.XXXXXX")
  initdb -D "$PGDATA_SCRATCH" -U khoya --auth=trust -E UTF8 --no-instructions >"$SCRATCH/initdb.log" 2>&1
  postgres -D "$PGDATA_SCRATCH" -p "$PG_PORT" -c listen_addresses=127.0.0.1 -c unix_socket_directories="$PGDATA_SCRATCH" \
    -c max_connections=$max >"$SCRATCH/pg.log" 2>&1 &
  PG=$!
  PIDS="$PIDS $PG"
  wait_for "$SCRATCH/pg.log" "ready to accept connections"
  P="$PSQL -h 127.0.0.1 -p $PG_PORT -U khoya"
  $P -d postgres -q -c "CREATE DATABASE desk"
  $P -d desk -q -c "CREATE TABLE notices (id bigint PRIMARY KEY, notice text)"
  { header "postgres -c max_connections=$max (a new data folder, initdb --auth=trust); mela load --db --port $PG_PORT --phones N --every 1000 --for 10 --pace 64 ($RUNS runs each)" timed
    $P -d desk -A -t -c "SELECT version()"
    for s in max_connections shared_buffers work_mem synchronous_commit wal_sync_method commit_delay; do
      echo "$s = $($P -d desk -A -t -c "SHOW $s")"
    done
    for phones in "$@"; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/kib"; : >"$SCRATCH/conn"
      for r in $(seq 1 "$RUNS"); do
        # (In the VM, lines left on port 5432 do not matter once it listens.)
        [ $OS = vm ] || room "$phones"
        $P -d desk -q -c "TRUNCATE notices"
        load --port "$PG_PORT" --phones "$phones" --every 1000 --for 10 --pace 64 >"$SCRATCH/load.txt" &
        LOADER=$!
        # While the phones sit quiet (2.5 s after the last startup):
        # the processes, and their memory.
        i=0
        until [ "$(pgrep -P "$PG" | wc -l)" -ge "$phones" ] || [ $i -ge 600 ]; do sleep 0.1; i=$((i + 1)); done
        sleep 1
        kids=$(pgrep -P "$PG" | tr '\n' ' ')
        nkids=$(echo $kids | wc -w | tr -d ' ')
        rss=$(ps -o rss= -p "$(echo $kids | tr ' ' ',')" | awk '{s += $1} END {print s}')
        if [ $OS = mac ]; then
          args=$(for k in $kids; do printf -- '-p %s ' "$k"; done)
          # footprint(1): each page counted once, however many processes map it.
          own=$(footprint $args 2>/dev/null | awk '/TOTAL/ {l = $0} END {print l}')
          once=$(echo "$own" | awk '{v = $1; u = $2; if (u == "MB") v *= 1024; if (u == "GB") v *= 1048576; if (u == "B") v /= 1024; printf "%d\n", v}')
        else
          once=$(for k in $kids; do awk '/^Pss:/ {print $2}' "/proc/$k/smaps_rollup"; done | awk '{s += $1} END {print s}')
        fi
        wait "$LOADER"
        grep -e 'refused' "$SCRATCH/load.txt" | sed "s/^/run $r: /"
        echo "$phones phones, run $r: $nkids processes under the postmaster; their resident memory added up: $rss KiB; each page counted once: $once KiB ($(awk -v a="$once" -v n="$phones" 'BEGIN {printf "%.0f", a / n}') KiB a connection); $(rate) queries a second; median $(p50) ms, 99th percentile $(p99) ms"
        rate >>"$SCRATCH/rate"; p50 >>"$SCRATCH/p50"; p99 >>"$SCRATCH/p99"
        awk -v a="$once" -v n="$phones" 'BEGIN {printf "%.0f\n", a / n}' >>"$SCRATCH/kib"
        sed -n 's/.* all in \([0-9.]*\) s.*/\1/p' "$SCRATCH/load.txt" >>"$SCRATCH/conn"
        sleep 2
      done
      all_runs "$SCRATCH/rate" "postgres, $phones phones, queries a second" "a second"
      all_runs "$SCRATCH/p50" "postgres, $phones phones, median" ms
      all_runs "$SCRATCH/p99" "postgres, $phones phones, 99th percentile" ms
      all_runs "$SCRATCH/kib" "postgres, $phones phones, memory a connection (each page once)" KiB
      all_runs "$SCRATCH/conn" "postgres, $phones phones, all connected and ready" s
    done
    [ $OS = mac ] || pg_wall
    echo "== the postmaster's log, the lines that are not routine"
    grep -v -e 'LOG:  checkpoint' -e 'LOG:  database system' -e 'LOG:  starting' -e 'LOG:  listening' "$SCRATCH/pg.log" | sed 's/^[0-9-]* [0-9:.]* [A-Z]* \[[0-9]*\] //' | sort | uniq -c | sort -rn | head -n 10 | tidy
  } >"$RAW/$PRE-pg.txt"
  if [ $OS = mac ]; then
    { header "the Mac's limits on processes (sysctl)"
      echo "kern.maxproc = $(sysctl -n kern.maxproc)"
      echo "kern.maxprocperuid = $(sysctl -n kern.maxprocperuid)"
      echo "processes this login runs now: $(ps -U "$(id -u)" -o pid= | wc -l | tr -d ' ')"
    } >"$RAW/$PRE-pg-limits.txt"
  fi
  pg_ctl -D "$PGDATA_SCRATCH" stop -m fast >/dev/null 2>&1 || true
  [ $OS = mac ] || pkill -9 -u "$(id -u)" -x postgres || true
  wait "$PG" 2>/dev/null || true
  rm -rf "$PGDATA_SCRATCH"
  PGDATA_SCRATCH=
  PIDS=
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  psql_runs
  store_run
  commit_runs
  crash_runs
  ladder_runs
  busy_runs
  pgbench_run
  pg_ladder
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  psql_runs
  commit_runs
  crash_runs
  ladder_runs
  busy_runs
  pg_ladder
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.11\.0$' "$RAW/$PRE-version.txt"
  grep -q '^test result: ok\. 2[0-9] passed' "$RAW/$PRE-test.txt"
  grep -q '^(1 row)$' "$RAW/$PRE-psql.txt"
  grep -q '^(3 rows)$' "$RAW/$PRE-psql.txt"
  grep -q '^DELETE 1$' "$RAW/$PRE-psql.txt"
  grep -q 'mela reads INSERT, SELECT and DELETE on notices, not UPDATE' "$RAW/$PRE-psql.txt"
  grep -q 'relation "pg_class" does not exist' "$RAW/$PRE-psql.txt"
  grep -q 'SslRequest, 8 bytes' "$RAW/$PRE-wire.txt"
  grep -q 'queued N (1 byte: no SSL)' "$RAW/$PRE-wire.txt"
  grep -q 'read 56 bytes' "$RAW/$PRE-wire.txt"
  grep -q 'queued R AuthenticationOk (9 bytes)' "$RAW/$PRE-wire.txt"
  grep -q 'queued Z ReadyForQuery (6 bytes)' "$RAW/$PRE-wire.txt"
  [ "$(grep -c 'acknowledged before the crash: [0-9]*; in the table after the restart: [0-9]*; lost: 0;' "$RAW/$PRE-crash.txt")" -ge 3 ]
  grep -q ' 0 refused' "$RAW/$PRE-ladder.txt"
  ! grep -q ' [1-9][0-9]* refused' "$RAW/$PRE-ladder.txt"
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  grep -q 'flushed: SSTable 1 ' "$RAW/$CH-store.txt"
  grep -q 'compacted' "$RAW/$CH-store.txt"
  grep -q 'read 3: in memory (a tombstone: deleted)' "$RAW/$CH-store.txt"
  grep -q '^(0 rows)$' "$RAW/$CH-store.txt"
  grep -q '^    39$' "$RAW/$CH-store.txt"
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
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
