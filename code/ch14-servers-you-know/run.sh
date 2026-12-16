#!/bin/sh
# Chapter 14, "Servers you know: nginx, Redis, Netty, Kafka and ScyllaDB":
# reruns every run the chapter quotes, each into results/raw/ch14-NAME.txt
# (the lab VM's into results/raw/ch14-vm-NAME.txt), and checks the facts
# that do not change from machine to machine. For the author and the
# verifiers; a reader's commands are in README.md.
#   sh code/ch14-servers-you-know/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=kafka)
#   sh code/ch14-servers-you-know/run.sh mac    the Mac only
#   sh code/ch14-servers-you-know/run.sh vm     inside the lab VM (the Mac
#                                       part runs it there with
#                                       linux-box.sh run)
# Follows code/lab/run-template.sh. The Mac part is short: the versions and
# byhand.py (mela has no new code; nginx, Redis, Netty and Kafka run in the
# lab VM only). The VM needs the lab script's web, broker, java, netty and
# kafka parts. Builds niced with 2 jobs into code/lab/out/ch14. Every server
# listens on 127.0.0.1 (10000 and up) and is stopped even when a step fails
# (the trap); Kafka's data and logs are deleted at the end. ScyllaDB is not
# run (its licence, research/scylla-seastar.md section 7). About 25 minutes
# in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch14
SLUG=ch14-servers-you-know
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
    OS=mac PRE=$CH ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PRE=$CH-vm ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac
PORT=$BOX_SERVER_PORT          # mela desk and Netty: 10000
WEB=10080 REDIS=10379 KAFKA_PORT=10092
NETTY=${NETTY:-4.2.22.Final}
NETTY_OLD=${NETTY_OLD:-4.1.142.Final}
NETTY_DIR=${NETTY_DIR:-$HOME/netty}
KAFKA_DIR=${KAFKA_DIR:-$HOME/kafka_2.13-4.4.0}
G="Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent."

want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }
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

# --- the Mac: the version and byhand.py, then the lab VM's part ---
if [ $OS = mac ]; then
  nice -n 19 cargo build -q --release -j 2
  { header "mela --version"; "$CARGO_TARGET_DIR/release/mela" --version; } >"$RAW/$PRE-version.txt"
  grep -q "^mela 0.14.0" "$RAW/$PRE-version.txt"
  byhand() {
    { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
      python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
    grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
  }
  [ "$PART" = all ] || { byhand; echo "$CH: the Mac part done"; exit 0; }
  sh "$CODE/lab/linux-box.sh" run "$BOOK" \
    "CARGO_TARGET_DIR=\$HOME/work/target RUNS=$RUNS ONLY=$ONLY sh code/$SLUG/run.sh vm 1>&2 &&
     tar -C results/raw -cf - \$(cd results/raw && ls $CH-vm-*)" |
    tar -C "$RAW" -xf -
  for f in "$RAW/$CH"-*.txt; do
    if grep -q -e "$HOME" -e "/home/" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
      echo "$CH: $f names a home folder, the login or the host" >&2
      exit 1
    fi
  done
  byhand
  echo "$CH: all runs match the book (results/raw/$CH-*.txt)"
  exit 0
fi

# ======================= the lab VM from here on =======================
for t in nginx wrk redis-server redis-benchmark java javac jcmd strace; do
  command -v $t >/dev/null || { echo "$CH: no $t: sh code/lab/linux-box.sh setup web broker java" >&2; exit 1; }
done
[ -d "$NETTY_DIR/$NETTY" ] || { echo "$CH: no Netty jars: the lab script's netty part" >&2; exit 1; }
[ -x "$KAFKA_DIR/bin/kafka-server-start.sh" ] || { echo "$CH: no Kafka: the lab script's kafka part" >&2; exit 1; }
ulimit -n 250000

listening() { ss -Htln "( sport = :$1 )" | grep -q .; }
owner() { ss -Htlnp "( sport = :$1 )" | sed -n 's/.*pid=\([0-9]*\).*/\1/p' | head -n 1; }
PIDS=
MASTER=
cleanup() {
  [ -z "$MASTER" ] || pkill -9 -P "$MASTER" 2>/dev/null || true
  for p in $PIDS; do kill -9 "$p" 2>/dev/null || true; done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  pkill -9 -f "kafka.Kafka $SLUG/kafka.properties" 2>/dev/null || true
  pkill -9 -f "NettyEcho" 2>/dev/null || true
  rm -rf "$SCRATCH/kafka" "$SCRATCH/kafka-logs" "$SCRATCH/aof" "$SCRATCH/nginx"
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for p in $PORT $WEB $REDIS $KAFKA_PORT 10093; do
  if listening $p; then echo "$CH: port $p is busy" >&2; exit 1; fi
done
# No home folder, no login: paths in a trace are written from the code
# folder, and the user as <user>.
scrub() { sed -e "s#$CODE/#./#g" -e "s#$HOME#~#g" -e "s#$(id -un)#<user>#g"; }
# Merge strace -f's "unfinished ... resumed" pairs into one line, with the
# time the call returned.
merge() {
  awk '{ pid = $1 }
       / <unfinished \.\.\.>$/ { l = $0; sub(/ <unfinished \.\.\.>$/, "", l); held[pid] = l; next }
       /<\.\.\. [a-z0-9_]+ resumed>/ && (pid in held) {
         r = $0; sub(/^.*<\.\.\. [a-z0-9_]+ resumed>/, "", r)
         l = held[pid]; sub(/ [0-9:.]+ /, " " $2 " ", l); print l r; delete held[pid]; next }
       { print }' "$1"
}
median() { sort -n "$1" | awk '{v[NR] = $1} END {
  if (NR % 2) m = v[(NR + 1) / 2]; else m = (v[NR / 2] + v[NR / 2 + 1]) / 2
  printf "%.10g\n", m }'; }
all_runs() {
  echo "$2, all runs: the median of the runs $(median "$1") $3 ($(sort -n "$1" | head -n 1) to $(sort -n "$1" | tail -n 1))"
}
cpu() { awk -v t="$(getconf CLK_TCK)" '{printf "%.2f", ($14 + $15) / t}' "/proc/$1/stat"; }
threads() { ls "/proc/$1/task" | wc -l | tr -d ' '; }

# --- the builds: mela (a copy), the Netty echo server against both Netty
# versions ---
nice -n 19 cargo build -q --release -j 2
MELA=$SCRATCH/mela
cp "$CARGO_TARGET_DIR/release/mela" "$MELA"
cp_for() { ls "$NETTY_DIR/$1"/*.jar | tr '\n' ':'; }
for v in $NETTY $NETTY_OLD; do
  mkdir -p "$SCRATCH/netty-$v"
  nice -n 19 javac -nowarn -Xlint:-deprecation -d "$SCRATCH/netty-$v" -cp "$(cp_for $v)" \
    referees/netty-echo/NettyEcho.java 2>/dev/null
done

versions() {
  want versions || return 0
  { header "mela --version; nginx -v; redis-server --version; java -version; the Netty jars; kafka-topics.sh --version; strace -V; wrk -v"
    "$MELA" --version
    nginx -v 2>&1
    redis-server --version | cut -d ' ' -f 1-3
    java -version 2>&1 | head -n 1
    for v in $NETTY $NETTY_OLD; do echo "netty $v: $(ls "$NETTY_DIR/$v" | tr '\n' ' ')"; done
    echo "kafka $("$KAFKA_DIR/bin/kafka-topics.sh" --version 2>/dev/null | head -n 1)"
    strace -V | head -n 1
    wrk -v 2>&1 | head -n 1 | cut -d ' ' -f 1-2
    dpkg-query -W -f '${Package} ${Version}\n' nginx redis-server openjdk-25-jdk-headless 2>/dev/null || true
  } >"$RAW/$PRE-version.txt"
}

# ============================== nginx ==============================
# nginx -p PREFIX -c CONF from the chapter's folder; its pid file, its
# temporary folders and the 1-worker copy of the config in $SCRATCH/nginx.
NGX=$CODE/$SLUG/nginx
ngx_start() {
  mkdir -p "$SCRATCH/nginx"
  rm -rf "$NGX/tmp"; mkdir -p "$NGX/tmp"
  if [ -n "${TRACE_ON:-}" ]; then
    strace -f -tt -o "$SCRATCH/nginx.trace" nginx -p "$NGX/" -c "$1" -e stderr 2>"$SCRATCH/nginx.log" &
  else
    nginx -p "$NGX/" -c "$1" -e stderr 2>"$SCRATCH/nginx.log" &
  fi
  PIDS="$PIDS $!"
  i=0
  until listening $WEB && [ -s "$NGX/tmp/nginx.pid" ]; do
    i=$((i + 1)); [ $i -le 100 ] || { echo "$CH: nginx did not start" >&2; cat "$SCRATCH/nginx.log" >&2; exit 1; }
    sleep 0.1
  done
  sleep 1
  MASTER=$(cat "$NGX/tmp/nginx.pid")
  WORKERS=$(pgrep -P "$MASTER" | tr '\n' ' ')
}
ngx_stop() {
  kill -QUIT "$MASTER" 2>/dev/null || true
  i=0
  while listening $WEB && [ $i -lt 50 ]; do sleep 0.1; i=$((i + 1)); done
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  rm -rf "$NGX/tmp"
}
# The processes, by the kernel's count: pid, parent, threads, name.
ngx_ps() {
  ps -o pid=,ppid=,nlwp=,comm= -p "$MASTER" | awk '{print "master: pid " $1 ", parent " $2 ", threads " $3 ", " $4}'
  for w in $WORKERS; do
    ps -o pid=,ppid=,nlwp=,comm= -p "$w" | awk '{print "worker: pid " $1 ", parent " $2 ", threads " $3 ", " $4}'
  done
}
# From a trace: each worker's calls on the listening line (fd 3, or 4 with
# reuseport), and one phone's calls from its accept4 to its close, with the
# epoll_pwait calls of that worker and any call of another of its threads.
ngx_trace() {
  merge "$SCRATCH/nginx.trace" | scrub >"$SCRATCH/nginx.merged"
  echo "-- the workers put the listening line on their epoll sets:"
  for w in $WORKERS; do
    grep -E "^$w .* epoll_ctl\([0-9]+, EPOLL_CTL_ADD, [34], " "$SCRATCH/nginx.merged" | head -n 2
  done
  echo "-- one phone, from the accept to the close:"
  awk '!f && / accept4\(/ && / = [0-9]+$/ { n = $NF; w = $1; f = 1; print; next }
       f && ($1 == w || / pread64\(| write\([0-9]+, "\\1\\0/) &&
            ($0 ~ " (recvfrom|writev|pread64|openat|close|read|write)\\(" || / epoll_ctl\(/ || / epoll_pwait\(/) { print }
       f && $0 ~ " close\\(" n "\\)" { exit }' "$SCRATCH/nginx.merged" | grep -v "EAGAIN" | head -n 40
}
nginx_trace() {
  want nginx || return 0
  { header "strace -f -tt -o FILE nginx -p ch14-servers-you-know/nginx/ -c CONF -e stderr; curl -s http://127.0.0.1:$WEB/gudiya.photo (one phone, one request); $(nginx -v 2>&1)"
    for conf in nginx.conf nginx-lock.conf nginx-reuseport.conf nginx-aio.conf; do
      echo "== $conf"
      TRACE_ON=1 ngx_start "$conf"
      ngx_ps
      echo "-- ss -Htlnp: the listening lines on port $WEB, and who holds each"
      ss -Htlnp "( sport = :$WEB )" | awk '{print $1, $4, $6}'
      curl -s -o "$SCRATCH/photo" -w "curl: %{http_code}, %{size_download} bytes\n" "http://127.0.0.1:$WEB/gudiya.photo"
      sleep 1.2
      ngx_stop
      ngx_trace
      if [ $conf = nginx-lock.conf ]; then
        echo "-- with the lock: each worker's epoll_pwait calls by their time limit (ms), and the listening line taken off and put back"
        for w in $WORKERS; do
          echo "worker $w: $(grep -E "^$w .* epoll_pwait\(" "$SCRATCH/nginx.merged" | sed 's/.*, \([-0-9]*\), NULL, 8).*/\1/' | sort -n | uniq -c | awk '{printf "%s calls with %s ms; ", $1, $2}')"
          echo "worker $w: $(grep -c -E "^$w .* epoll_ctl\([0-9]+, EPOLL_CTL_ADD, 3, " "$SCRATCH/nginx.merged" || true) EPOLL_CTL_ADD and $(grep -c -E "^$w .* epoll_ctl\([0-9]+, EPOLL_CTL_DEL, 3, " "$SCRATCH/nginx.merged" || true) EPOLL_CTL_DEL of the listening line"
        done
      fi
      echo
    done
  } >"$RAW/$PRE-nginx-trace.txt"
}
# wrk against one worker and two: requests a second, each worker's CPU
# seconds, and how many of wrk's lines each worker held (its open files
# during the run, less those before).
nginx_wrk() {
  want nginx || return 0
  sed 's/^worker_processes 2;.*/worker_processes 1;          # one worker, as chapter 9/' \
    "$NGX/nginx.conf" >"$NGX/nginx-one.conf"
  { header "wrk -t 4 -c 100 -d 10s http://127.0.0.1:$WEB/gudiya.photo; nginx -p ch14-servers-you-know/nginx/ -c nginx.conf (2 workers), and the same with worker_processes 1; $(wrk -v 2>&1 | head -n 1 | cut -d ' ' -f 1-2); $(nginx -v 2>&1) ($RUNS runs each)" timed
    for conf in nginx-one.conf nginx.conf; do
      n=$(grep -o '^worker_processes [0-9]*' "$NGX/$conf" | cut -d ' ' -f 2)
      : >"$SCRATCH/rate"; : >"$SCRATCH/cpu"
      for r in $(seq 1 "$RUNS"); do
        ngx_start "$conf"
        set --; for w in $WORKERS; do set -- "$@" "$(cpu "$w")" "$(ls /proc/"$w"/fd | wc -l)"; done
        before="$*"
        wrk -t 4 -c 100 -d 10s "http://127.0.0.1:$WEB/gudiya.photo" >"$SCRATCH/wrk.txt" &
        W=$!
        sleep 5
        held=; for w in $WORKERS; do held="$held $(ls /proc/"$w"/fd | wc -l)"; done
        wait $W
        line="$n worker(s), run $r: $(awk '/^Requests\/sec/ {print $2}' "$SCRATCH/wrk.txt") requests a second; $(grep -c 'Non-2xx' "$SCRATCH/wrk.txt" || true) lines with errors"
        total=0; k=0; set -- $before
        for w in $WORKERS; do
          c0=$1 f0=$2; shift 2; k=$((k + 1))
          f1=$(echo $held | cut -d ' ' -f $k)
          used=$(awk -v a="$(cpu "$w")" -v b="$c0" 'BEGIN {printf "%.2f", a - b}')
          total=$(awk -v a="$total" -v b="$used" 'BEGIN {printf "%.2f", a + b}')
          line="$line; worker $k: $used CPU-seconds, $((f1 - f0)) of wrk's lines"
        done
        echo "$line"
        awk '/^Requests\/sec/ {print $2}' "$SCRATCH/wrk.txt" >>"$SCRATCH/rate"
        echo "$total" >>"$SCRATCH/cpu"
        ngx_stop
      done
      all_runs "$SCRATCH/rate" "$n worker(s), requests a second" "a second"
      all_runs "$SCRATCH/cpu" "$n worker(s), CPU-seconds of all workers in 10 s" s
    done
  } >"$RAW/$PRE-nginx-wrk.txt"
  rm -f "$NGX/nginx-one.conf"
}

# ============================== Redis ==============================
redis_start() {
  redis-server --port $REDIS --bind 127.0.0.1 --save '' "$@" >"$SCRATCH/redis.log" 2>&1 &
  RS=$!; PIDS="$PIDS $RS"
  i=0; until redis-cli -p $REDIS PING >/dev/null 2>&1; do
    i=$((i + 1)); [ $i -le 100 ] || { echo "$CH: redis-server did not start" >&2; cat "$SCRATCH/redis.log" >&2; exit 1; }
    sleep 0.1
  done
}
redis_stop() { redis-cli -p $REDIS SHUTDOWN NOSAVE >/dev/null 2>&1 || true; wait "$RS" 2>/dev/null || true; PIDS=; }
redis_names() { ps -L -o tid=,comm= -p "$1" | awk '{print "  thread " $1 ": " $2}'; }
redis_trace() {
  want redis || return 0
  { header "strace -f -tt -o FILE redis-server --port $REDIS --bind 127.0.0.1 --save '' --appendonly no; redis-cli -p $REDIS SET notice-1 'Gudiya, ...' (88 bytes less its newline); ps -L; $(redis-server --version | cut -d ' ' -f 1-3)"
    strace -f -tt -o "$SCRATCH/redis.trace" redis-server --port $REDIS --bind 127.0.0.1 --save '' --appendonly no >"$SCRATCH/redis.log" 2>&1 &
    S=$!; PIDS="$PIDS $S"
    i=0; until redis-cli -p $REDIS PING >/dev/null 2>&1; do i=$((i + 1)); [ $i -le 100 ] || exit 1; sleep 0.1; done
    sleep 1
    P=$(owner $REDIS)
    echo "-- the server's threads (ps -L), as started:"
    redis_names "$P"
    redis-cli -p $REDIS SET notice-1 "$G"
    sleep 0.5
    kill -INT "$P"; wait "$S" 2>/dev/null || true; PIDS=
    merge "$SCRATCH/redis.trace" | scrub >"$SCRATCH/redis.merged"
    echo "-- the main thread, from the SET's accept4 to its line closing (its reads of /proc left out):"
    n=$(grep -m 1 ' read(.*notice-1' "$SCRATCH/redis.merged" | sed 's/.* read(\([0-9]*\),.*/\1/')
    at=$(grep -n ' read(.*notice-1' "$SCRATCH/redis.merged" | head -n 1 | cut -d : -f 1)
    from=$(head -n "$at" "$SCRATCH/redis.merged" | grep -n " accept4(.*) = $n\$" | tail -n 1 | cut -d : -f 1)
    sed -n "$from,\$p" "$SCRATCH/redis.merged" |
      awk -v m="$P" -v n="$n" '$1 != m { next }
           / epoll_pwait\(/ || / epoll_ctl\(/ || / accept4\(/ || $0 ~ " (read|write|close)\\(" n "[,)]" { print }
           $0 ~ " close\\(" n "\\)" { exit }' | head -n 20
    echo "-- the main thread's epoll_pwait calls by their time limit (ms), all of the run:"
    grep -E "^$P .* epoll_pwait\(" "$SCRATCH/redis.merged" | sed 's/.*, \([-0-9]*\), NULL, 8).*/\1/' | sort -n | uniq -c | sort -rn | head -n 6 | awk '{print "  " $1 " calls with " $2 " ms"}'
    echo "-- with --io-threads 4 (ps -L):"
    redis_start --appendonly no --io-threads 4
    redis_names "$(owner $REDIS)"
    redis_stop
  } >"$RAW/$PRE-redis-trace.txt"
}
# Where the work goes: redis-benchmark (SET and GET, 100 lines, its own 4
# threads), with io-threads 1 and 4; each thread's CPU seconds during it.
redis_io() {
  want redis || return 0
  { header "redis-server --port $REDIS --save '' --appendonly no [--io-threads 4]; redis-benchmark -p $REDIS -t set,get -n 1000000 -c 100 --threads 4 -q; each thread's CPU seconds from /proc ($RUNS runs each)" timed
    for io in 1 4; do
      : >"$SCRATCH/set"; : >"$SCRATCH/get"; : >"$SCRATCH/main"
      for r in $(seq 1 "$RUNS"); do
        redis_start --appendonly no --io-threads $io
        P=$(owner $REDIS)
        for t in /proc/$P/task/*; do echo "$(basename "$t") $(awk -v k="$(getconf CLK_TCK)" '{printf "%.2f", ($14 + $15) / k}' "$t/stat")"; done >"$SCRATCH/cpu0"
        redis-benchmark -p $REDIS -t set,get -n 1000000 -c 100 --threads 4 -q 2>&1 | tr '\r' '\n' | grep 'requests per second' >"$SCRATCH/bench.txt"
        line="io-threads $io, run $r:"
        while read -r tid c0; do
          c1=$(awk -v k="$(getconf CLK_TCK)" '{printf "%.2f", ($14 + $15) / k}' "/proc/$P/task/$tid/stat")
          name=$(cat "/proc/$P/task/$tid/comm")
          d=$(awk -v a="$c1" -v b="$c0" 'BEGIN {printf "%.2f", a - b}')
          case $name in redis-server|io_thd_*) line="$line $name $d s;" ;; esac
          [ "$name" = redis-server ] && echo "$d" >>"$SCRATCH/main"
        done <"$SCRATCH/cpu0"
        echo "$line $(tr '\n' ' ' <"$SCRATCH/bench.txt")"
        sed -n 's/^SET: \([0-9.]*\) requests.*/\1/p' "$SCRATCH/bench.txt" >>"$SCRATCH/set"
        sed -n 's/^GET: \([0-9.]*\) requests.*/\1/p' "$SCRATCH/bench.txt" >>"$SCRATCH/get"
        redis_stop
      done
      all_runs "$SCRATCH/set" "io-threads $io, SET" "a second"
      all_runs "$SCRATCH/get" "io-threads $io, GET" "a second"
      all_runs "$SCRATCH/main" "io-threads $io, the main thread's CPU" s
    done
  } >"$RAW/$PRE-redis-io.txt"
}
# The append-only file, each appendfsync setting: SETs a second with 100
# lines (each waits for its answer before the next), the file on the VM's
# disk; then one run of each under strace, to count the writes and syncs
# and see which thread syncs.
redis_aof() {
  want redis || return 0
  { header "redis-server --port $REDIS --save '' --dir lab/out/ch14/aof --appendonly yes --appendfsync always|everysec|no; redis-benchmark -p $REDIS -t set -n 200000 -c 100 -q ($RUNS runs each); then one run of 100000 under sudo strace -f -c -p PID, and one under sudo strace -f -e trace=fdatasync" timed
    for pol in always everysec no; do
      : >"$SCRATCH/set"
      for r in $(seq 1 "$RUNS"); do
        rm -rf "$SCRATCH/aof"; mkdir -p "$SCRATCH/aof"
        redis_start --dir "$SCRATCH/aof" --appendonly yes --appendfsync $pol
        out=$(redis-benchmark -p $REDIS -t set -n 200000 -c 100 -q 2>&1 | tr '\r' '\n' | grep 'requests per second')
        redis_stop
        echo "appendfsync $pol, run $r: $out"
        echo "$out" | sed -n 's/^SET: \([0-9.]*\) requests.*/\1/p' >>"$SCRATCH/set"
      done
      all_runs "$SCRATCH/set" "appendfsync $pol, SET" "a second"
    done
    for pol in always everysec; do
      rm -rf "$SCRATCH/aof"; mkdir -p "$SCRATCH/aof"
      redis_start --dir "$SCRATCH/aof" --appendonly yes --appendfsync $pol
      P=$(owner $REDIS)
      sudo strace -f -c -p "$P" -o "$SCRATCH/calls.txt" 2>/dev/null &
      T=$!; sleep 1
      redis-benchmark -p $REDIS -t set -n 100000 -c 100 -q >/dev/null 2>&1
      sudo kill -INT $T 2>/dev/null || true; wait $T 2>/dev/null || true
      echo "== appendfsync $pol, 100000 SETs under strace -f -c (the server's calls, all threads):"
      grep -E ' (fdatasync|fsync|write|read|epoll_pwait)$' "$SCRATCH/calls.txt"
      sudo strace -f -tt -e trace=fdatasync -p "$P" -o "$SCRATCH/sync.txt" 2>/dev/null &
      T=$!; sleep 1
      redis-benchmark -p $REDIS -t set -n 20000 -c 100 -q >/dev/null 2>&1
      sleep 1.2
      sudo kill -INT $T 2>/dev/null || true; wait $T 2>/dev/null || true
      echo "-- which thread called fdatasync (its name, its calls):"
      merge "$SCRATCH/sync.txt" | awk '/fdatasync\(/ {print $1}' | sort | uniq -c | while read -r n tid; do
        echo "  $(cat /proc/"$P"/task/"$tid"/comm 2>/dev/null || echo "thread $tid"): $n"
      done
      redis_stop
    done
    rm -rf "$SCRATCH/aof"
  } >"$RAW/$PRE-redis-aof.txt"
}

# ============================== Netty ==============================
netty_cmd() {
  case $1 in
    netty-epoll) echo "java --enable-native-access=ALL-UNNAMED -cp $(cp_for $NETTY)$SCRATCH/netty-$NETTY NettyEcho epoll $PORT" ;;
    netty-nio) echo "java --enable-native-access=ALL-UNNAMED -cp $(cp_for $NETTY)$SCRATCH/netty-$NETTY NettyEcho nio $PORT" ;;
    netty-old) echo "java --enable-native-access=ALL-UNNAMED -cp $(cp_for $NETTY_OLD)$SCRATCH/netty-$NETTY_OLD NettyEcho epoll $PORT" ;;
    desk) echo "$MELA desk --port $PORT" ;;
  esac
}
server() {
  : >"$SCRATCH/server.log"
  if [ -n "${TRACE_ON:-}" ]; then
    strace -f -tt -o "$SCRATCH/strace.txt" $(netty_cmd "$1") >"$SCRATCH/server.log" 2>&1 &
  else
    $(netty_cmd "$1") >"$SCRATCH/server.log" 2>&1 &
  fi
  SERVER=$!; PIDS="$PIDS $SERVER"
  i=0; until listening $PORT; do
    i=$((i + 1)); [ $i -le 300 ] || { echo "$CH: $1 did not start" >&2; cat "$SCRATCH/server.log" >&2; exit 1; }
    sleep 0.1
  done
  sleep 1
  SPID=$(owner $PORT); PIDS="$PIDS $SPID"
}
stop_server() {
  kill -9 "$SPID" 2>/dev/null || true
  kill "$SERVER" 2>/dev/null || true
  for p in $PIDS; do wait "$p" 2>/dev/null || true; done
  PIDS=
  i=0; while ss -Htan "( sport = :$PORT )" | grep -v '^LISTEN' | grep -q . && [ $i -lt 90 ]; do sleep 1; i=$((i + 1)); done
}
netty_trace() {
  want netty || return 0
  { header "strace -f -tt -o FILE java ... NettyEcho epoll|nio $PORT (Netty $NETTY, and $NETTY_OLD); mela call --port $PORT --framed --times 2 --every 200 (one phone, three messages of 92 bytes: two at once, the third 200 ms later)"
    for name in netty-epoll netty-old netty-nio; do
      : >"$SCRATCH/strace.txt"
      TRACE_ON=1 server "$name"
      "$MELA" call --port "$PORT" --framed --times 2 --every 200 >"$SCRATCH/call.txt"
      sleep 0.5
      echo "== $name: $(grep -m 1 listening "$SCRATCH/server.log" | grep -o '[0-9.]*Final'); its threads by name (ps -L), after one phone:"
      ps -L -o comm= -p "$SPID" | sort | uniq -c | sort -rn | awk '{c = $1; $1 = ""; print "  " c " x" $0}'
      stop_server
      echo "-- from the accept to the close: the phone's calls, every epoll_ctl, and every epoll_pwait with a line lit (thread, time, call):"
      merge "$SCRATCH/strace.txt" |
        awk '!f && / accept4?\(.*\) = [0-9]+$/ { n = $NF; f = 1; print; next }
             f && ($0 ~ " (read|write|recvfrom|sendto|writev|readv|close)\\(" n "[,)]" || / epoll_ctl\(/ ||
                   / accept4?\(/ || (/ epoll_pwait2?\(/ && / = [1-9][0-9]*$/)) { print }
             f && $0 ~ " close\\(" n "\\)" { exit }' | scrub | head -n 40
      echo
    done
  } >"$RAW/$PRE-netty-trace.txt"
}
# Chapter 13's crowd, the same tool and settings: 100,000 phones from 64
# addresses, each sends once; 10 s steady (10,000 messages a second); 10 s
# busy (10,000 phones sending as fast as answered); memory, CPU and threads
# read between the parts.
field() { grep -e "$2" "$1" | head -n 1 | sed -n "$3"; }
side() {
  want side || return 0
  { header "SERVER on port $PORT; mela load --echo --port $PORT --phones 100000 --from-ips $BOX_SOURCE_IPS --every 10000 --busy 10000 --for 10 --threads 4 --watch PID ($RUNS runs each)" timed
    for name in desk netty-epoll netty-nio; do
      for m in conn kib threads busy_rate busy_cpu steady_p50; do : >"$SCRATCH/$m"; done
      for r in $(seq 1 "$RUNS"); do
        server "$name"
        "$MELA" load --echo --port "$PORT" --phones 100000 --from-ips "$BOX_SOURCE_IPS" --every 10000 \
          --busy 10000 --for 10 --threads 4 --watch "$SPID" >"$SCRATCH/load.txt"
        said=$(grep -v -e "phones 0," -e "listening" "$SCRATCH/server.log" | grep -v WARNING | tail -n 1)
        names=$(ps -L -o comm= -p "$SPID" | sort | uniq -c | sort -rn | head -n 3 | awk '{c = $1; $1 = ""; printf "%s x%s; ", c, $0}')
        stop_server
        sed "s/^/$name, run $r: /" "$SCRATCH/load.txt"
        [ -z "$said" ] || echo "$name, run $r: the server said at the end: $said"
        echo "$name, run $r: its threads by name at the end: $names"
        f=$SCRATCH/load.txt
        field "$f" 'all in' 's/.*all in \([0-9.]*\) s.*/\1/p' >>"$SCRATCH/conn"
        field "$f" 'bytes a phone' 's/.*: \([0-9-]*\) bytes a phone.*/\1/p' >>"$SCRATCH/kib"
        field "$f" 'quiet phones' 's/.*; \([0-9]*\) threads*$/\1/p' >>"$SCRATCH/threads"
        field "$f" 'steady: each back' 's/.*median \([0-9.]*\) ms.*/\1/p' >>"$SCRATCH/steady_p50"
        field "$f" 'count: busy, for' 's/.*answered (\([0-9.]*\) a second).*/\1/p' >>"$SCRATCH/busy_rate"
        field "$f" 'server, busy' 's/.*busy: \([0-9.]*\)% of one core.*/\1/p' >>"$SCRATCH/busy_cpu"
      done
      all_runs "$SCRATCH/conn" "$name: all 100000 connected and answered once, in" s
      all_runs "$SCRATCH/kib" "$name: the server's own memory a quiet phone" bytes
      all_runs "$SCRATCH/threads" "$name: the server's threads" ""
      all_runs "$SCRATCH/steady_p50" "$name: steady, each back in, median" ms
      all_runs "$SCRATCH/busy_rate" "$name: busy, 10000 phones, messages a second" "a second"
      all_runs "$SCRATCH/busy_cpu" "$name: busy, the server's CPU" "% of one core"
    done
  } >"$RAW/$PRE-side.txt"
}

# ============================== Kafka ==============================
kafka() {
  want kafka || return 0
  K=$KAFKA_DIR/bin
  { header "kafka-storage.sh format --standalone -t ID -c ch14-servers-you-know/kafka.properties; KAFKA_HEAP_OPTS='-Xmx1G -Xms1G' kafka-server-start.sh ch14-servers-you-know/kafka.properties; jcmd PID Thread.print; kafka-producer-perf-test.sh and kafka-consumer-perf-test.sh (100000 records of 88 bytes) under sudo strace -f -c -p PID; kafka-console-consumer.sh under sudo strace -f -e trace=sendfile; Kafka $("$K/kafka-topics.sh" --version 2>/dev/null | head -n 1)"
    rm -rf "$SCRATCH/kafka" "$SCRATCH/kafka-logs"; mkdir -p "$SCRATCH/kafka-logs"
    "$K/kafka-storage.sh" format --standalone -t "$("$K/kafka-storage.sh" random-uuid)" \
      -c "$SLUG/kafka.properties" >/dev/null 2>&1
    LOG_DIR=$SCRATCH/kafka-logs KAFKA_HEAP_OPTS="-Xmx1G -Xms1G" "$K/kafka-server-start.sh" "$SLUG/kafka.properties" \
      >"$SCRATCH/kafka.log" 2>&1 &
    KS=$!; PIDS="$PIDS $KS"
    i=0; until grep -q "Kafka Server started" "$SCRATCH/kafka.log"; do
      i=$((i + 1)); [ $i -le 600 ] || { echo "$CH: kafka did not start" >&2; tail -n 20 "$SCRATCH/kafka.log" >&2; exit 1; }
      sleep 0.1
    done
    sleep 2
    P=$(owner $KAFKA_PORT); PIDS="$PIDS $P"
    echo "the broker: $(threads "$P") threads; resident $(awk '/^VmRSS/ {print $2}' "/proc/$P/status") KiB"
    echo "-- its threads by name (jcmd PID Thread.print), the network and the request handlers:"
    jcmd "$P" Thread.print 2>/dev/null | sed -n 's/^"\([^"]*\)".*/\1/p' |
      grep -E 'acceptor|network-thread|request-handler' | sort -V | awk '{print "  " $0}'
    echo "-- every thread, by name with its numbers as N:"
    jcmd "$P" Thread.print 2>/dev/null | sed -n 's/^"\([^"]*\)".*/\1/p' | sed -E 's/[0-9]+/N/g' |
      sort | uniq -c | sort -rn | awk '{c = $1; $1 = ""; print "  " c " x" $0}'
    "$K/kafka-topics.sh" --bootstrap-server 127.0.0.1:$KAFKA_PORT --create --topic notices \
      --partitions 1 --replication-factor 1 >/dev/null 2>&1
    sudo strace -f -c -p "$P" -o "$SCRATCH/calls.txt" 2>/dev/null &
    T=$!; sleep 2
    "$K/kafka-producer-perf-test.sh" --topic notices --num-records 100000 --record-size 88 --throughput -1 \
      --producer-props bootstrap.servers=127.0.0.1:$KAFKA_PORT acks=1 2>/dev/null | tail -n 1 | sed 's/^/producer: /'
    "$K/kafka-consumer-perf-test.sh" --bootstrap-server 127.0.0.1:$KAFKA_PORT --topic notices --messages 100000 \
      2>/dev/null | tail -n 1 | awk -F', ' '{print "consumer: " $5 " records, " $6 " a second"}'
    sudo kill -INT $T 2>/dev/null || true; wait $T 2>/dev/null || true
    echo "-- the broker's calls while both ran (sudo strace -f -c), the ones the chapter names:"
    grep -E ' (epoll_pwait|epoll_ctl|read|write|writev|readv|sendfile|fsync|fdatasync|futex|pwrite64)$' "$SCRATCH/calls.txt"
    tail -n 1 "$SCRATCH/calls.txt"
    echo "-- the topic's folder (ls -l, sizes in bytes):"
    ls -l "$SCRATCH/kafka/notices-0" | awk 'NR > 1 {print "  " $5, $9}'
    sudo strace -f -tt -e trace=sendfile -p "$P" -o "$SCRATCH/send.txt" 2>/dev/null &
    T=$!; sleep 2
    timeout 30 "$K/kafka-console-consumer.sh" --bootstrap-server 127.0.0.1:$KAFKA_PORT --topic notices \
      --from-beginning --max-messages 3 >/dev/null 2>&1 || true
    sleep 1
    sudo kill -INT $T 2>/dev/null || true; wait $T 2>/dev/null || true
    echo "-- one consumer from the beginning, its first sendfile calls (thread, time, call):"
    merge "$SCRATCH/send.txt" | grep 'sendfile(' | head -n 6
    merge "$SCRATCH/send.txt" | awk '/sendfile\(/ {print $1}' | sort -u | while read -r tid; do
      echo "  thread $tid is $(jcmd "$P" Thread.print 2>/dev/null | grep -E "nid=($tid|$(printf 0x%x "$tid")) " | sed -n 's/^"\([^"]*\)".*/\1/p')"
    done
    sudo strace -f -y -e trace=fsync,fdatasync -p "$P" -o "$SCRATCH/sync.txt" 2>/dev/null &
    T=$!; sleep 2
    "$K/kafka-producer-perf-test.sh" --topic notices --num-records 20000 --record-size 88 --throughput -1 \
      --producer-props bootstrap.servers=127.0.0.1:$KAFKA_PORT acks=1 >/dev/null 2>&1
    sleep 2
    sudo kill -INT $T 2>/dev/null || true; wait $T 2>/dev/null || true
    echo "-- 20000 more records under strace -f -y -e trace=fsync,fdatasync: the syncs, by file (from lab/out/ch14):"
    merge "$SCRATCH/sync.txt" | sed -n 's/.*sync([0-9]*<\([^>]*\)>.*/\1/p' | sed "s#^$SCRATCH/##" |
      sort | uniq -c | sort -rn | awk '{print "  " $1 " of " $2}'
    "$K/kafka-server-stop.sh" >/dev/null 2>&1 || true
    i=0; while listening $KAFKA_PORT && [ $i -lt 300 ]; do sleep 0.1; i=$((i + 1)); done
    kill -9 "$P" 2>/dev/null || true
    for p in $PIDS; do wait "$p" 2>/dev/null || true; done
    PIDS=
    du -sh "$SCRATCH/kafka" | awk '{print "the broker\x27s data before it was deleted: " $1}'
    rm -rf "$SCRATCH/kafka" "$SCRATCH/kafka-logs"
  } >"$SCRATCH/kafka.out"
  scrub <"$SCRATCH/kafka.out" >"$RAW/$PRE-kafka.txt"
}

versions
nginx_trace
nginx_wrk
redis_trace
redis_io
redis_aof
netty_trace
side
kafka

# --- the checks: the facts the chapter quotes are still there ---
if [ -z "$ONLY" ]; then
  grep -q "^mela 0.14.0" "$RAW/$PRE-version.txt"
  t=$RAW/$PRE-nginx-trace.txt
  # nginx's workers: edge-triggered lines; the listening line shared with
  # EPOLLEXCLUSIVE by default, without it under the lock; two listening
  # lines with reuseport; 32 more threads a worker with aio threads.
  sed -n '/^== nginx.conf/,/^== nginx-lock/p' "$t" | grep -q 'EPOLL_CTL_ADD, 3, {events=EPOLLIN|EPOLLEXCLUSIVE'
  sed -n '/^== nginx.conf/,/^== nginx-lock/p' "$t" | grep -q 'EPOLLIN|EPOLLRDHUP|EPOLLET'
  ! sed -n '/^== nginx-lock/,/^== nginx-reuseport/p' "$t" | grep -q 'EPOLLEXCLUSIVE'
  [ "$(sed -n '/^== nginx-reuseport/,/^== nginx-aio/p' "$t" | grep -c '^LISTEN')" -eq 2 ]
  [ "$(sed -n '/^== nginx-aio/,$p' "$t" | grep -c '^worker: .*threads 33,')" -eq 2 ]
  grep -q 'curl: 200, 30720 bytes' "$t"
  [ "$(grep -c ' 0 lines with errors' "$RAW/$PRE-nginx-wrk.txt")" -eq $((2 * RUNS)) ]
  # Redis: one loop, level-triggered (no EPOLLET), its bio threads, and
  # io threads when asked.
  grep -q 'bio_aof' "$RAW/$PRE-redis-trace.txt"
  grep -q 'io_thd_3' "$RAW/$PRE-redis-trace.txt"
  ! grep -q 'EPOLLET' "$RAW/$PRE-redis-trace.txt"
  grep -q 'write(.*"+OK\\r\\n", 5) = 5' "$RAW/$PRE-redis-trace.txt"
  sed -n '/^== appendfsync always/,/^== appendfsync everysec/p' "$RAW/$PRE-redis-aof.txt" | grep -q '  redis-server: '
  sed -n '/^== appendfsync everysec/,$p' "$RAW/$PRE-redis-aof.txt" | grep -q '  bio_aof: '
  # Netty: 4.2 arms its lines without EPOLLET, 4.1 with it.
  sed -n '/^== netty-epoll/,/^== netty-old/p' "$RAW/$PRE-netty-trace.txt" | grep 'EPOLL_CTL_ADD' | grep -v -q 'EPOLLET'
  sed -n '/^== netty-old/,/^== netty-nio/p' "$RAW/$PRE-netty-trace.txt" | grep -q 'EPOLLET'
  [ "$(grep -c ', 0 refused;' "$RAW/$PRE-side.txt")" -eq $((3 * RUNS)) ]
  [ "$(grep -c ' 0 wrong answers, 0 lines lost' "$RAW/$PRE-side.txt")" -eq $((3 * RUNS)) ]
  # Kafka: one acceptor and three network threads for the listener, eight
  # request handlers, and sendfile for the consumer.
  grep -q 'data-plane-kafka-socket-acceptor-PLAINTEXT' "$RAW/$PRE-kafka.txt"
  [ "$(grep -c '^  data-plane-kafka-network-thread-1-PLAINTEXT' "$RAW/$PRE-kafka.txt")" -eq 3 ]
  grep -q ' sendfile(' "$RAW/$PRE-kafka.txt"
  grep -q '^  thread [0-9]* is data-plane-kafka-network-thread' "$RAW/$PRE-kafka.txt"
fi
for f in "$RAW/$PRE"-*.txt; do
  if grep -q -e "$HOME" -e "/home/" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
    echo "$CH: $f names a home folder, the login or the host" >&2
    exit 1
  fi
done
cleanup
for p in $PORT $WEB $REDIS $KAFKA_PORT 10093; do
  if listening $p; then echo "$CH: port $p is still in use" >&2; exit 1; fi
done
echo "$CH: the VM's runs match the book (results/raw/$PRE-*.txt)"
