#!/bin/sh
# Chapter 17, "What goes wrong, and the close": reruns every run the
# chapter quotes, each into results/raw/ch17-NAME.txt (the lab VM's into
# results/raw/ch17-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch17-what-goes-wrong/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=shed)
#   sh code/ch17-what-goes-wrong/run.sh mac    the Mac only
#   sh code/ch17-what-goes-wrong/run.sh vm     inside the lab VM (the Mac
#                                              part runs it there with
#                                              linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs and runs a copy
# of mela (another build of the shared target cannot change it under a
# run). Servers listen on 127.0.0.1 (the Mac: 2354; the VM: 10050, and
# 10100 to 10103 for the shards' own ports), and are stopped even when a
# step fails (the trap). Every database folder is a scratch folder under
# code/lab/out/ch17, deleted after each run. On the Mac a run goes up to
# 10,000 phones and the script rests until the Mac's old lines are gone
# (chapter 4). In the VM, the server runs on CPUs 0 to 3 and the load tool
# on CPUs 4 to 7 (taskset), up to a million phones from 64 addresses
# (127.1.0.x), with chapter 16's limits raised by code/lab/million-limits.sh
# (apply ports queue) and put back at the end (undo); a run stops early if
# the VM has less than 1 GiB of memory left. About 45 minutes on the Mac,
# 20 minutes in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch17
SLUG=ch17-what-goes-wrong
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
    OS=mac PRE=$CH DPORT=$PORT_DB SERVE= TOOL= ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PRE=$CH-vm DPORT=$((BOX_SERVER_PORT + 50))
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
if [ $OS = mac ]; then ulimit -n 30000; fi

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
# db NAME ARGS...: mela db on a new scratch folder $SCRATCH/data-NAME.
db() {
  DATA=$SCRATCH/data-$1
  shift
  rm -rf "$DATA"
  server db.log "$MELA" db --port "$DPORT" --dir "$DATA" "$@"
  wait_for "$SCRATCH/db.log" "before the first phone|loops: on the line"
}
dbload() { nice -n 5 $TOOL "$MELA" load --db --port "$DPORT" "$@"; }
# rest: wait until the server's port has no lines left from the last run
# (the Mac's TIME_WAIT lines hold its ports for about 30 s, chapter 4).
rest() {
  i=0
  if [ $OS = mac ]; then
    while [ "$(netstat -an -p tcp | grep -c "\.$DPORT .*TIME_WAIT")" -gt 300 ] && [ $i -lt 90 ]; do
      sleep 1; i=$((i + 1))
    done
  else
    while ss -Htan "( sport >= :$BOX_SERVER_PORT and sport < :$((BOX_SERVER_PORT + 200)) )" | grep -v '^LISTEN' | grep -q . && [ $i -lt 120 ]; do
      sleep 1; i=$((i + 1))
    done
  fi
  return 0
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
tidy() { sed -e "s|$CODE/|code/|g" -e "s|$SCRATCH/|code/lab/out/ch17/|g"; }
want() { [ -z "$ONLY" ] || case " $ONLY " in *" $1 "*) true ;; *) false ;; esac; }
# From the database tool's count ($SCRATCH/load.txt).
L=$SCRATCH/load.txt
rate() { sed -n 's/.* answered (\([0-9.]*\) a second).*/\1/p' "$L"; }
goodput() { sed -n 's/.*goodput \([0-9.]*\) answers in time a second.*/\1/p' "$L"; }
in_time_share() { sed -n 's/.*asked (\([0-9.]*\)% of the questions sent).*/\1/p' "$L"; }
refused_share() { sed -n 's/.*; refused \([0-9.]*\)% of them.*/\1/p' "$L"; }
g50() { sed -n 's/.*the answers in time: median \([0-9.]*\) ms.*/\1/p' "$L"; }
g99() { sed -n 's/.*the answers in time: .*99th percentile \([0-9.]*\) ms.*/\1/p' "$L"; }
a50() { sed -n 's/.*each answered in: median \([0-9.]*\) ms.*/\1/p' "$L"; }
a99() { sed -n 's/.*each answered in: .*99th percentile \([0-9.]*\) ms.*/\1/p' "$L"; }
unanswered() { sed -n 's/.*no answer by the end \([0-9]*\);.*/\1/p' "$L"; }
# The loop's CPU in the server's reports while the phones asked (the
# seconds from 3 to 18): their median.
loop_cpu() {
  grep "the loop's CPU" "$SCRATCH/db.log" | sed -n '3,18p' |
    sed -n "s/.*the loop's CPU: \([0-9.]*\)% of a core.*/\1/p" >"$SCRATCH/v"
  median "$SCRATCH/v"
}

# The overload on the Mac: one loop, each question with chapter 15's
# fingerprint, 1,500 rounds (--work 1500), so that the loop, not the Mac's
# loopback, is what runs out: it then answers about 9,500 questions a
# second. 10,000 phones, 90% reads, each phone's patience 2 s.
WORK="--work 1500"
ASK="--phones 10000 --threads 4 --open --patience 2000 --carry --reads 90 --for 20 --series"
MODES="none newest oldest deadlines both"
rules() {
  case $1 in
    none) echo "" ;;
    newest) echo "--max-queue 1 --shed newest" ;;
    oldest) echo "--max-queue 1 --shed oldest" ;;
    deadlines) echo "--deadlines" ;;
    both) echo "--deadlines --max-queue 1 --shed oldest" ;;
  esac
}

# --- 17.2: what one loop answers when it is never idle: 1,000 of the
# 10,000 phones ask again as soon as they hear back ---
capacity_runs() {
  want capacity || return 0
  { header "mela db $WORK; mela load --db --phones 10000 --threads 4 --busy 1000 --reads 90 --for 5 ($RUNS runs)" timed
    : >"$SCRATCH/rate"; : >"$SCRATCH/cpu"
    for r in $(seq 1 "$RUNS"); do
      rest
      db cap $WORK
      dbload --phones 10000 --threads 4 --busy 1000 --reads 90 --for 5 >"$L"
      stop_server
      echo "run $r: $(grep 'answered (' "$L")"
      rate >>"$SCRATCH/rate"
    done
    all_runs "$SCRATCH/rate" "busy, one loop, $WORK, answered" "a second"
  } >"$RAW/$PRE-capacity.txt"
}

# --- 17.2 to 17.9: the calm run (a question every 2 s from each phone),
# then twice the loop's capacity (every 500 ms) under each rule ---
shed_runs() {
  want shed || return 0
  { header "mela db $WORK [RULES]; mela load --db $ASK --every MS ($RUNS runs each; RULES as each block says)" timed
    for mode in calm $MODES; do
      if [ $mode = calm ]; then every=2000; r_=""; else every=500; r_=$(rules $mode); fi
      : >"$SCRATCH/good"; : >"$SCRATCH/share"; : >"$SCRATCH/ref"; : >"$SCRATCH/g50"; : >"$SCRATCH/g99"
      : >"$SCRATCH/rate"; : >"$SCRATCH/cpu"; : >"$SCRATCH/a50"; : >"$SCRATCH/a99"
      echo "== $mode: mela db $WORK $r_; load --every $every"
      for r in $(seq 1 "$RUNS"); do
        rest
        db $mode $WORK $r_
        dbload $ASK --every $every >"$L"
        sleep 0.5
        stop_server
        echo "$mode, run $r: $(grep 'goodput' "$L" | sed 's/^Chetan.s count: //'); answers in time: median $(g50) ms, 99th percentile $(g99) ms; every answer: median $(a50) ms, 99th percentile $(a99) ms; all answers $(rate) a second; the loop's CPU $(loop_cpu)%"
        goodput >>"$SCRATCH/good"; in_time_share >>"$SCRATCH/share"; refused_share >>"$SCRATCH/ref"
        g50 >>"$SCRATCH/g50"; g99 >>"$SCRATCH/g99"; a50 >>"$SCRATCH/a50"; a99 >>"$SCRATCH/a99"; rate >>"$SCRATCH/rate"; loop_cpu >>"$SCRATCH/cpu"
        if [ $r = 1 ]; then
          { echo "== $mode, run 1, the tool's count"; cat "$L"
            echo "== $mode, run 1, the server's reports, seconds 5, 10 and 20"
            grep -E "^mela db: (5|10|20)\.[0-9]+ s:" "$SCRATCH/db.log"; } | tidy >"$SCRATCH/first-$mode.txt"
        fi
      done
      all_runs "$SCRATCH/good" "$mode, goodput" "answers in time a second"
      all_runs "$SCRATCH/share" "$mode, answered in time" "% of the questions sent"
      all_runs "$SCRATCH/ref" "$mode, refused" "% of the questions sent"
      all_runs "$SCRATCH/g50" "$mode, the answers in time, median" ms
      all_runs "$SCRATCH/g99" "$mode, the answers in time, 99th percentile" ms
      all_runs "$SCRATCH/a50" "$mode, every answer, in time or not, median" ms
      all_runs "$SCRATCH/a99" "$mode, every answer, in time or not, 99th percentile" ms
      all_runs "$SCRATCH/rate" "$mode, all answers" "a second"
      all_runs "$SCRATCH/cpu" "$mode, the loop's CPU" "% of a core"
    done
  } >"$RAW/$PRE-shed.txt"
  { header "the first run of each rule in $PRE-shed.txt, in full: the tool's count with --series (one line a second) and the server's reports" timed
    for mode in calm $MODES; do cat "$SCRATCH/first-$mode.txt"; done
  } >"$RAW/$PRE-series.txt"
}

# --- 17.3: where the questions wait with no rules: the server's lines'
# Recv-Q (netstat), 10 s into the overload ---
queue_run() {
  want queue || return 0
  [ $OS = mac ] || return 0
  { header "mela db $WORK; mela load --db $ASK --every 500; netstat -an -p tcp after 10 s: the server's lines on port $DPORT, their Recv-Q added up" timed
    for mode in none both; do
      rest
      db q-$mode $WORK $(rules $mode)
      dbload $ASK --every 500 >"$L" &
      T=$!
      sleep 11
      netstat -an -p tcp | awk -v p="127.0.0.1.$DPORT" '$4 == p && $6 == "ESTABLISHED" {n++; s += $2; if ($2 > 0) w++; if ($2 > m) m = $2}
        END {printf "%d lines; %d with bytes waiting; Recv-Q added up: %d bytes; the most on one line: %d bytes\n", n, w, s, m}' |
        sed "s/^/$mode, 10 s in: /"
      grep -E "^mela db: 1[01]\.[0-9]+ s: waiting in mela" "$SCRATCH/db.log" | head -n 1 | sed "s/^/$mode, 10 s in: /"
      wait "$T"
      stop_server
    done
  } >"$RAW/$PRE-queue.txt"
}

# --- 17.8: the door, with psql as the referee: two phones on the line,
# --max-phones 2, then psql ---
door_run() {
  want door || return 0
  if [ $OS = mac ]; then
    PSQL=$(_lab clients)/clients/pg/bin/psql
    [ -x "$PSQL" ] || PSQL=psql
  else
    PSQL=psql
  fi
  command -v "$PSQL" >/dev/null 2>&1 || [ -x "$PSQL" ] || return 0
  rest
  db door --max-phones 2
  { header "mela db --max-phones 2; mela load --db --phones 2 --every 500 --for 4 meanwhile; $($PSQL --version)"
    dbload --phones 2 --threads 1 --every 500 --for 4 >"$L" &
    T=$!
    sleep 1
    echo "== psql -h 127.0.0.1 -p $DPORT -U khoya -d desk -c \"SELECT count(*) FROM notices\""
    $PSQL -h 127.0.0.1 -p "$DPORT" -U khoya -d desk -c "SELECT count(*) FROM notices" 2>&1 | sed "s|$PSQL|psql|" || true
    wait "$T"
    echo "== the same, after the two phones hung up"
    $PSQL -h 127.0.0.1 -p "$DPORT" -U khoya -d desk -c "SELECT count(*) FROM notices" 2>&1 || true
    sleep 1.2
    echo "== the server's last report"
    grep "refused:" "$SCRATCH/db.log" | tail -n 1
  } >"$RAW/$PRE-door.txt"
  stop_server
}

# --- 17.14: the last notice, with psql ---
found_run() {
  want found || return 0
  [ $OS = mac ] || return 0
  PSQL=$(_lab clients)/clients/pg/bin/psql
  [ -x "$PSQL" ] || PSQL=psql
  command -v "$PSQL" >/dev/null 2>&1 || [ -x "$PSQL" ] || return 0
  rest
  db found
  { header "mela db; $($PSQL --version): the notice, then its update, with psql's timing on" timed
    P="$PSQL -h 127.0.0.1 -p $DPORT -U khoya -d desk"
    $P -c "INSERT INTO notices VALUES (1, 'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.')" 2>&1
    printf '%s\n' '\timing on' \
      "INSERT INTO notices VALUES (1, 'Gudiya, 5 years, red frock: found, with her family.');" \
      "SELECT * FROM notices WHERE id = 1;" | $P 2>&1
  } >"$RAW/$PRE-found.txt"
  stop_server
}

# --- the lab VM: a million phones (chapter 16's limits) ---
# sample LOG: every 2 s, the VM's free memory, the kernel's TCP memory,
# and the server's lines' Recv-Q added up (every third sample: ss walks a
# million lines); stops the run if less than 1 GiB is left.
sample() {
  n=0
  while kill -0 "$SERVER" 2>/dev/null; do
    avail=$(awk '/^MemAvailable:/ {print $2}' /proc/meminfo)
    tcp=$(awk '/^TCP:/ {print $NF}' /proc/net/sockstat)
    line="$(date +%s.%N | cut -c1-14) MemAvailable $avail kB; TCP mem $tcp pages"
    if [ $((n % 3)) = 0 ]; then
      line="$line; $(ss -Htn state established "( sport = :$DPORT )" 2>/dev/null |
        awk '{n++; s += $1; if ($1 > 0) w++} END {printf "server lines %d, %d with bytes waiting, Recv-Q added up %d bytes", n, w, s}')"
    fi
    echo "$line"
    if [ "$avail" -lt 1048576 ]; then
      echo "stopped: under 1 GiB of memory left"
      pkill -f "$MELA load" || true
      kill "$SERVER" 2>/dev/null || true
      break
    fi
    n=$((n + 1))
    sleep 2
  done
}
MILLION="--phones 1000000 --from-ips $BOX_SOURCE_IPS --threads 4 --open --patience 2000 --carry --reads 90 --for 30 --series"
vm_runs() {
  want million || return 0
  [ $OS = vm ] || return 0
  sudo prlimit --nofile=$BOX_NOFILE:$BOX_NOFILE --pid $$
  ulimit -n "$BOX_NOFILE"
  # Chapter 16's limits for a million (ports and the listen queue), put
  # back at the end whatever happens, as chapter 16's run.sh does.
  sudo sh "$CODE/lab/million-limits.sh" apply ports queue >/dev/null
  trap 'cleanup; sudo sh "$CODE/lab/million-limits.sh" undo >/dev/null 2>&1 || true' EXIT
  { header "mela db --shards 4 [RULES]; mela load --db $MILLION --every MS; the samples every 2 s (one run each: a run takes several minutes)" timed
    echo "tcp_mem (pages of 4 KiB): $(cat /proc/sys/net/ipv4/tcp_mem)"
    # Every 10 s (chapter 16's calm million), then every 5 s: 200,000
    # questions a second against four shards that answer about 130,000
    # (chapter 16's wall), as many as the tool's four threads send on time.
    # The door: 500,000 phones, 100,000 questions a second.
    for spec in "10000 none" "10000 both" "5000 none" "5000 both" "5000 door"; do
      set -- $spec
      every=$1 mode=$2
      case $mode in
        none) r_= ;;
        both) r_="$(rules both) --max-inbox 10000" ;;
        door) r_="$(rules both) --max-inbox 10000 --max-phones 500000" ;;
      esac
      rest
      db m-$mode --shards 4 $r_
      sample >"$SCRATCH/samples.txt" &
      S=$!
      dbload $MILLION --every $every >"$L" 2>&1 || true
      sleep 1
      hw=$(awk '/^VmHWM/ {print $2}' "/proc/$SERVER/status" 2>/dev/null || echo 0)
      stop_server
      wait "$S" 2>/dev/null || true
      echo "== every $every ms, $mode: mela db --shards 4 $r_"
      cat "$L"
      echo "the server: VmHWM $hw kB (the most it held)"
      echo "-- the server's reports, every fifth second"
      grep -E "^mela db: [0-9]*[05]\.[0-9]+ s:" "$SCRATCH/db.log" | tidy
      echo "-- the samples"
      cat "$SCRATCH/samples.txt"
    done
  } >"$RAW/$PRE-million.txt"
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  want test && { header "cargo test --release --lib (shed, db, shards, pgload) (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- shed:: db:: shards:: pgload:: 2>/dev/null |
      grep -E '^test (shed::|db::|shards::|pgload::|result)'
  } >"$RAW/$PRE-test.txt"
  capacity_runs
  shed_runs
  queue_run
  door_run
  found_run
  want lines && { header "mela's own code: the Rust files under code/mela/src, their lines (tests included), and the files that say unsafe"
    echo "$(find mela/src -name '*.rs' | wc -l | tr -d ' ') files, $(cat $(find mela/src -name '*.rs') | wc -l | tr -d ' ') lines"
    echo "files with 'unsafe' outside comments: $(grep -l -E '^[^/]*unsafe' $(find mela/src -name '*.rs') | sort | tr '\n' ' ')"
    echo "mela's dependencies (mela/Cargo.toml): $(sed -n '/^\[dependencies\]/,/^\[/p' mela/Cargo.toml | grep -E '^[a-z]' | tr '\n' ' ')"
  } >"$RAW/$PRE-lines.txt"
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  want version && { header "mela --version; nproc; uname -r; sysctl kernel.io_uring_disabled"
    "$MELA" --version; nproc; uname -r; sysctl kernel.io_uring_disabled 2>&1 || true; } >"$RAW/$PRE-version.txt"
  vm_runs
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.17\.0$' "$RAW/$PRE-version.txt"
fi
if [ $OS = vm ] && { [ -z "$ONLY" ] || want million; }; then
  # The door: half the million turned away with 53300, the rest answered.
  grep -q 'turned away at the door 500000$' "$RAW/$PRE-million.txt"
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
  grep -q 'FATAL:  sorry, too many clients already' "$RAW/$PRE-door.txt"
  grep -q 'found, with her family' "$RAW/$PRE-found.txt"
  # With no rules, nothing is refused; with each rule, something is.
  grep -q '^none, refused, all runs: the median of the runs 0 ' "$RAW/$PRE-shed.txt"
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
