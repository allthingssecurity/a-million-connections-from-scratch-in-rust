#!/bin/sh
# Chapter 10, "A message broker": reruns every run the chapter quotes,
# each into results/raw/ch10-NAME.txt (the lab VM's into
# results/raw/ch10-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch10-broker/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=fanout)
#   sh code/ch10-broker/run.sh mac    the Mac only
#   sh code/ch10-broker/run.sh vm     inside the lab VM (the Mac part runs it
#                                     there with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1 (the Mac: mela broker on 2379, Redis's server on
# 2390; the VM: mela broker on 10000, Redis's server on 10001) and stops
# it, even when a step fails (the trap). The Mac's fan-out takes 10,000 of
# its ports each run; before each, rest until the Mac's ports are free
# again (chapter 4). The Mac part needs redis-server on the PATH (Homebrew's
# redis); the VM part needs Ubuntu's (inside-lab-vm-setup.sh broker).
# About 12 minutes on the Mac and 15 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch10
SLUG=ch10-broker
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
    OS=mac PORT=$PORT_BROKER PRE=$CH REDIS_PORT=$PORT_SPARE PHONES=$MAC_MAX_CONNS READERS=2 FROM=0 SOFT=330
    # redis-cli: the one setup.sh built (Before you start), or Homebrew's.
    CLI=$(_lab clients)/clients/bin/redis-cli
    [ -x "$CLI" ] || CLI=$(command -v redis-cli) ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT PRE=$CH-vm REDIS_PORT=$((BOX_SERVER_PORT + 1)) PHONES=100000 READERS=4 SOFT=450
    FROM=$BOX_SOURCE_IPS CLI=$(command -v redis-cli) ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac
command -v redis-server >/dev/null || { echo "$CH: no redis-server on the PATH" >&2; exit 1; }

busy() {
  if [ $OS = mac ]; then
    # Only this chapter's two ports: another chapter's runs may use the rest.
    lsof -nP -iTCP:"$PORT" -iTCP:"$REDIS_PORT" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport = :$PORT or sport = :$REDIS_PORT )" | grep -q .
  fi
}
PIDS=
cleanup() {
  for p in $PIDS; do
    for kid in $(pgrep -P "$p"); do kill "$kid" 2>/dev/null || true; done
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
# A copy of its own: the shared target/ may be rebuilt from another
# checkout while these runs go on.
cp "$CARGO_TARGET_DIR/release/mela" "$SCRATCH/mela"
MELA=$SCRATCH/mela
"$MELA" --version | grep -q '^mela 0\.10\.0$' || { echo "$CH: the build is not mela 0.10.0" >&2; exit 1; }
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
# free_port P: in the VM, until a server could bind port P (chapter 6).
free_port() {
  [ $OS = vm ] || return 0
  i=0
  until python3 -c 'import socket, sys
s = socket.socket()
s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
s.bind(("127.0.0.1", int(sys.argv[1])))' "$1" 2>/dev/null; do
    i=$((i + 1))
    [ $i -le 180 ] || { echo "$CH: port $1 still in use" >&2; exit 1; }
    sleep 1
  done
}
# run_bg CMD...: a server in the background, its log in $SCRATCH/server.log.
# On the Mac under /usr/bin/time -l, which prints the most memory it held
# ("maximum resident set size") when it stops.
run_bg() {
  : >"$SCRATCH/server.log"
  if [ $OS = mac ]; then
    /usr/bin/time -l "$@" >"$SCRATCH/server.log" 2>&1 &
  else
    "$@" >"$SCRATCH/server.log" 2>&1 &
  fi
  SERVER=$!
  PIDS="$PIDS $SERVER"
}
# pid_of: the server's own process (under time on the Mac).
pid_of() {
  if [ $OS = mac ]; then pgrep -P "$SERVER" | head -n 1; else echo "$SERVER"; fi
}
# broker ARGS...: mela broker in the background.
broker() {
  free_port "$PORT"
  run_bg "$MELA" broker --port "$PORT" "$@"
  wait_for "$SCRATCH/server.log" underneath
}
# redis ARGS...: Redis's server in the background, saving nothing to disk.
redis() {
  free_port "$REDIS_PORT"
  run_bg redis-server --port "$REDIS_PORT" --bind 127.0.0.1 --save '' --appendonly no \
    --maxclients 110000 --tcp-backlog 65535 "$@"
  i=0
  until "$CLI" -p "$REDIS_PORT" PING >/dev/null 2>&1; do
    i=$((i + 1)); [ $i -le 100 ] || { echo "$CH: redis-server did not start" >&2; cat "$SCRATCH/server.log" >&2; exit 1; }
    sleep 0.1
  done
}
# stop_server: SIGTERM to the server (Redis saves nothing: --save ''), and
# wait; on the Mac, time then prints the most memory it held.
stop_server() {
  if [ $OS = mac ]; then
    for kid in $(pgrep -P "$SERVER"); do kill "$kid" 2>/dev/null || true; done
  else
    kill "$SERVER" 2>/dev/null || true
  fi
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
# peak: the most memory the server held, in KiB: VmHWM in the VM (now,
# while it runs); on the Mac, time's line once it has stopped.
peak_vm() { awk '/^VmHWM/ {print $2}' "/proc/$(pid_of)/status"; }
peak_mac() { awk '/maximum resident set size/ {printf "%d\n", $1 / 1024}' "$SCRATCH/server.log"; }
# room N: before N new connections on the Mac, rest 35 s if the runs since
# the last rest would take more than 12,000 of the Mac's 16,384 ports for a
# phone's own end (each stays taken for 30 s after its call, chapter 4).
USED=0
room() {
  [ $OS = mac ] || return 0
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
# Paths as the reader's own: the code folder, not this machine's.
tidy() { sed -e "s|$CODE/|code/|g" -e "s/from 127\.[0-9.]*:[0-9][0-9]*/from 127.0.0.1:PORT/g"; }
if [ $OS = mac ]; then ulimit -n 20000; else ulimit -n 250000; fi
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }

# raw P: one subscriber and one publisher, by hand, in RESP: every byte
# each sends and gets back, escaped (CR as \r, LF as \n).
raw() {
  python3 - "$1" <<'EOF'
import socket, sys, time
port = int(sys.argv[1])
def show(b):
    return "".join(chr(x) if 32 <= x < 127 else {13: "\\r", 10: "\\n"}.get(x, "\\x%02x" % x) for x in b)
def recv(s, n):
    got = b""
    while len(got) < n:
        b = s.recv(n - len(got))
        if not b:
            break
        got += b
    return got
def talk(s, who, wire, n):
    s.sendall(wire)
    print(f"{who} sends {len(wire)} bytes: {show(wire)}")
    back = recv(s, n)
    print(f"{who} gets {len(back)} bytes: {show(back)}")
sub = socket.create_connection(("127.0.0.1", port))
pub = socket.create_connection(("127.0.0.1", port))
talk(sub, "subscriber", b"*2\r\n$9\r\nSUBSCRIBE\r\n$11\r\nkhoya-paaya\r\n", 41)
gudiya = b"Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.\n"
wire = b"*3\r\n$7\r\nPUBLISH\r\n$11\r\nkhoya-paaya\r\n$88\r\n" + gudiya + b"\r\n"
talk(pub, "publisher", wire, 4)
back = recv(sub, 130)
print(f"subscriber gets {len(back)} bytes: {show(back)}")
talk(sub, "subscriber", b"*1\r\n$4\r\nPING\r\n", 20)
talk(sub, "subscriber", b"*1\r\n$11\r\nUNSUBSCRIBE\r\n", 44)
talk(pub, "publisher", b"PING\r\n", 7)
talk(pub, "publisher", b"PUBLISH khoya-paaya anyone?\r\n", 4)
EOF
}

# --- 10.1 and 10.4: redis-cli against mela broker; the bytes it sends
# (--show), and every byte of a subscription by hand, against mela and
# against Redis's server ---
cli() {
  want cli || return 0
  broker --show
  { header "mela broker --show; $("$CLI" --version) --no-raw: PING, SUBSCRIBE khoya-paaya (in the background), PUBLISH, GET"
    echo "== redis-cli -p $PORT PING"
    "$CLI" -p "$PORT" PING
    echo "== redis-cli --no-raw -p $PORT SUBSCRIBE khoya-paaya (in the background, stopped after 1 s)"
    "$CLI" --no-raw -p "$PORT" SUBSCRIBE khoya-paaya >"$SCRATCH/sub.txt" 2>&1 &
    sub=$!
    sleep 0.5
    echo "== redis-cli --no-raw -p $PORT PUBLISH khoya-paaya 'Gudiya, 5 years, ...'"
    "$CLI" --no-raw -p "$PORT" PUBLISH khoya-paaya \
      'Gudiya, 5 years, red frock, lost near ghat 3. Her mother waits at the khoya-paaya tent.'
    sleep 0.5
    kill "$sub" 2>/dev/null || true
    wait "$sub" 2>/dev/null || true
    echo "== what the SUBSCRIBE terminal showed"
    grep -v '^$' "$SCRATCH/sub.txt" | grep -v 'Error: Server closed'
    echo "== redis-cli -p $PORT GET notice-1"
    "$CLI" -p "$PORT" GET notice-1 || true
    printf '%s\n' "== printf 'PING\\r\\n' | nc 127.0.0.1 $PORT (an inline command)"
    printf 'PING\r\n' | nc -w 1 127.0.0.1 "$PORT" | tr -d '\r'
    sleep 1.2
    echo "== the broker's log"
    grep -v -e 'loop:' "$SCRATCH/server.log" | tidy
  } >"$RAW/$PRE-cli.txt"
  stop_server
  broker
  raw "$PORT" >"$SCRATCH/raw-mela.txt"
  stop_server
  redis
  raw "$REDIS_PORT" >"$SCRATCH/raw-redis.txt"
  stop_server
  { header "a subscriber and a publisher by hand (python3, every byte), against mela broker and against $(redis-server --version | cut -d ' ' -f 1-3)"
    cat "$SCRATCH/raw-mela.txt"
    echo "== against Redis's server"
    if cmp -s "$SCRATCH/raw-mela.txt" "$SCRATCH/raw-redis.txt"; then
      echo "every byte the same as mela's"
    else
      diff "$SCRATCH/raw-mela.txt" "$SCRATCH/raw-redis.txt" || true
    fi
  } >"$RAW/$PRE-bytes.txt"
}

# --- 10.3: garbage closes only its own line; the tests ---
bad() {
  want bad || return 0
  broker
  { header "mela broker; python3: a good phone, then bad ones, then the good phone again"
    python3 - "$PORT" <<'EOF'
import socket, sys
port = int(sys.argv[1])
good = socket.create_connection(("127.0.0.1", port))
good.sendall(b"*1\r\n$4\r\nPING\r\n")
print("a good phone: PING ->", good.recv(100))
for wire in [b"*2\r\n$4\r\nPING\r\n+hello\r\n", b"*1\r\n$9999999\r\n",
             b"*3\r\n$7\r\nPUBLISH\r\n$11\r\nkhoya-paaya\r\n$5\r\nhelloXX",
             b"GET / HTTP/1.1\r\nHost: s\r\n\r\n"]:
    bad = socket.create_connection(("127.0.0.1", port))
    bad.sendall(wire)
    bad.settimeout(2)
    back = b""
    try:
        while True:
            b = bad.recv(65536)
            if not b:
                break
            back += b
        end = "then the broker hung up"
    except socket.timeout:
        end = "the line is still open"
    print(f"a bad phone sent {wire[:24]!r}: {back.decode(errors='replace').strip()!r}; {end}")
good.sendall(b"*1\r\n$4\r\nPING\r\n")
print("the good phone, again, on the same line: PING ->", good.recv(100))
EOF
    sleep 1.2
    echo "== the broker's log"
    grep -e 'protocol error' -e 'phones on the line' "$SCRATCH/server.log" | tidy
  } >"$RAW/$PRE-bad.txt"
  stop_server
  { header "cargo test -q --lib resp broker buffer (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- resp:: broker:: buffer:: 2>/dev/null | grep -E '^test (resp::|broker::|buffer::|result)'
  } >"$RAW/$PRE-test.txt"
}

# --- 10.5 and 10.6: the fan-out: $PHONES subscribers, the photo
# published 5 times, against mela (shared, then copied) and Redis ---
fanout() {
  want fanout || return 0
  { header "mela fanout --phones $PHONES --readers $READERS --times $RUNS$([ "$FROM" = 0 ] || echo " --from-ips $FROM"), against mela broker, mela broker --copy and redis-server ($(redis-server --version | cut -d ' ' -f 3)); the most memory each server held ($([ $OS = mac ] && echo '/usr/bin/time -l' || echo 'VmHWM in /proc/PID/status'))" timed
    for who in mela copy redis; do
      echo "== $who"
      room $((PHONES + 2))
      case $who in
        mela) broker; p=$PORT ;;
        copy) broker --copy; p=$PORT ;;
        redis) redis; p=$REDIS_PORT ;;
      esac
      if [ $OS = vm ]; then echo "threads in the server: $(ls "/proc/$(pid_of)/task" | wc -l)"; fi
      nice -n 5 "$MELA" fanout --port "$p" --phones "$PHONES" --readers "$READERS" --times "$RUNS" --from-ips "$FROM" || echo "$CH: fanout against $who failed"
      if [ $who = redis ]; then
        "$CLI" -p "$p" INFO commandstats | grep '^cmdstat_publish' | tr -d '\r'
        "$CLI" -p "$p" INFO memory | grep -e '^used_memory_peak:' -e '^used_memory_rss:' | tr -d '\r'
      else
        sleep 1.2
        grep 'PUBLISH khoya-paaya' "$SCRATCH/server.log"
      fi
      [ $OS = vm ] && echo "$who: the most the server held: $(peak_vm) KiB (VmHWM)"
      stop_server
      [ $OS = mac ] && echo "$who: the most the server held: $(peak_mac) KiB (time -l)"
      sleep 3
    done
  } >"$RAW/$PRE-fanout.txt"
}

# --- 10.6, the VM: one thread does it all: strace while 1,000 subscribers
# get one photo, mela and Redis ---
traced() {
  want strace || return 0
  [ $OS = vm ] || return 0
  { header "strace -f -yy -e trace=epoll_wait,epoll_pwait,read,recvfrom,write,writev,sendto -o FILE, while mela fanout --phones 1000 --times 1 runs; $(strace -V | head -n 1)"
    for who in mela redis; do
      echo "== $who"
      if [ $who = mela ]; then
        free_port "$PORT"
        run_bg strace -f -yy -e trace=epoll_wait,epoll_pwait,read,recvfrom,write,writev,sendto -o "$SCRATCH/strace.txt" \
          "$MELA" broker --port "$PORT"
        wait_for "$SCRATCH/server.log" underneath
        p=$PORT
      else
        free_port "$REDIS_PORT"
        run_bg strace -f -yy -e trace=epoll_wait,epoll_pwait,read,recvfrom,write,writev,sendto -o "$SCRATCH/strace.txt" \
          redis-server --port "$REDIS_PORT" --bind 127.0.0.1 --save '' --appendonly no
        until "$CLI" -p "$REDIS_PORT" PING >/dev/null 2>&1; do sleep 0.1; done
        p=$REDIS_PORT
      fi
      server=$(pgrep -P "$SERVER" | head -n 1)
      echo "threads in the server: $(ls "/proc/$server/task" | wc -l)"
      # (strace slows every call it traces, so the times are left out)
      "$MELA" fanout --port "$p" --phones 1000 --readers 2 --times 1 | grep 'publish 1' |
        sed 's/; the first after .*//'
      sleep 0.5
      # Each thread's name, by its id, for the lines below.
      for t in /proc/"$server"/task/*; do
        echo "${t##*/} $(cat "$t/comm")"
      done >"$SCRATCH/names.txt"
      kill "$server" 2>/dev/null || true
      wait "$SERVER" 2>/dev/null || true
      PIDS=
      # One line per thread: how many of each call it made (a call cut in
      # two by another thread's line counts once, at its start).
      awk '$2 ~ /^[a-z_0-9]+\(/ { split($2, c, "("); n[$1 " " c[1]]++ }
           END { for (k in n) print k, n[k] }' "$SCRATCH/strace.txt" | sort |
        awk 'NR == FNR { name[$1] = $2; next }
             { t[$1] = t[$1] ", " $2 " " $3 }
             END { for (k in t) print "a thread (" (k in name ? name[k] : "ended before the count") "):" substr(t[k], 2) }' "$SCRATCH/names.txt" - | sort
      # The calls that send to a phone: -yy names each call's file, and a
      # phone's line is a TCP one (a log write goes to a file or a pipe).
      echo "threads that wrote to a TCP line: $(awk '$2 ~ /^(write|writev|sendto)\([0-9]+<TCP/ {print $1}' "$SCRATCH/strace.txt" | sort -u | wc -l)"
    done
  } >"$RAW/$PRE-strace.txt"
}

# --- 10.6, the VM: redis-benchmark against both, PING and an empty PUBLISH ---
bench() {
  want bench || return 0
  [ $OS = vm ] || return 0
  { header "redis-benchmark -p P -n 200000 -c 50 -q -t ping_mbulk; and ... PUBLISH khoya-paaya hello (no subscribers); $(redis-benchmark --version 2>/dev/null | head -n 1)" timed
    for who in mela redis; do
      : >"$SCRATCH/ping"; : >"$SCRATCH/pub"
      for r in $(seq 1 "$RUNS"); do
        if [ $who = mela ]; then broker; p=$PORT; else redis; p=$REDIS_PORT; fi
        ping=$(redis-benchmark -p "$p" -n 200000 -c 50 -q -t ping_mbulk 2>/dev/null | tr '\r' '\n' | awk '/^PING_MBULK: [0-9]/ {print $2}')
        pub=$(redis-benchmark -p "$p" -n 200000 -c 50 -q PUBLISH khoya-paaya hello 2>/dev/null | tr '\r' '\n' | awk '/^PUBLISH khoya-paaya hello: [0-9]/ {print $4}')
        stop_server
        echo "$who, run $r: PING $ping requests a second; PUBLISH (to nobody) $pub requests a second"
        echo "$ping" >>"$SCRATCH/ping"; echo "$pub" >>"$SCRATCH/pub"
        sleep 2
      done
      all_runs "$SCRATCH/ping" "$who, PING, requests a second" "a second"
      all_runs "$SCRATCH/pub" "$who, PUBLISH, requests a second" "a second"
    done
  } >"$RAW/$PRE-bench.txt"
}

# --- 10.7 and 10.8: the phone that never reads, against mela and Redis,
# both with Redis's limits (32mb 8mb 60): photos until the hard limit;
# then SOFT photos (above the soft limit, under the hard, after what the
# kernel keeps: about 0.7 MB on the Mac, 2.6 MB in the lab VM) and a text
# a second until the soft limit's minute is up ---
slows() {
  want slow || return 0
  { header "mela broker (its limits: hard 32 MiB, soft 8 MiB for 60 s, Redis's); redis-server (client-output-buffer-limit pubsub 32mb 8mb 60, its default); mela slow [--photos $SOFT]" timed
    for who in mela redis; do
      for photos in 2000 $SOFT; do
        echo "== $who, mela slow --photos $photos"
        if [ $who = mela ]; then broker; p=$PORT; else redis; p=$REDIS_PORT; fi
        [ $who = redis ] && "$CLI" -p "$p" CONFIG GET client-output-buffer-limit | tr -d '\r' | paste -sd ' ' -
        "$MELA" slow --port "$p" --photos "$photos" --every 1000 --for 90
        if [ $who = redis ]; then
          "$CLI" -p "$p" INFO stats | grep '^client_output_buffer_limit_disconnections' | tr -d '\r'
          stop_server
          grep 'output buffer limits' "$SCRATCH/server.log" |
            sed -E 's/.*Client id=[0-9]+ .* (age=[0-9]+) .* (omem=[0-9]+) (tot-mem=[0-9]+) .*(scheduled to be closed ASAP|closed) (for overcoming of output buffer limits\.)/redis-server: Client ... \1 ... \2 \3 ... \4 \5/'
        else
          sleep 1.2
          stop_server
          grep -e '; cut off$' "$SCRATCH/server.log" | sed 's/^mela broker: [0-9.]* s: //'
        fi
      done
    done
  } >"$RAW/$PRE-slow.txt"
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  cli
  bad
  fanout
  slows
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  want version && { header "mela --version"; "$MELA" --version; redis-server --version; } >"$RAW/$PRE-version.txt"
  cli
  bad
  fanout
  traced
  bench
  slows
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.10\.0$' "$RAW/$PRE-version.txt"
  grep -q '^test result: ok\.' "$RAW/$PRE-test.txt"
  grep -q 'read 37 bytes: \*2\\r\\n\$9\\r\\nSUBSCRIBE' "$RAW/$PRE-cli.txt"
  grep -q '^3) "Gudiya, 5 years' "$RAW/$PRE-cli.txt"
  grep -q '^(integer) 1$' "$RAW/$PRE-cli.txt"
  grep -q '^PONG$' "$RAW/$PRE-cli.txt"
  grep -q '^subscriber gets 130 bytes: \*3\\r\\n\$7\\r\\nmessage' "$RAW/$PRE-bytes.txt"
  grep -q '^every byte the same as mela' "$RAW/$PRE-bytes.txt"
  grep -q "^the good phone, again, on the same line: PING -> b'+PONG" "$RAW/$PRE-bad.txt"
  [ "$(grep -c 'then the broker hung up' "$RAW/$PRE-bad.txt")" -eq 3 ]
  grep -q "unknown command 'Host:'\"; the line is still open" "$RAW/$PRE-bad.txt"
  [ "$(grep -c 'the reply said '"$PHONES"'; '"$PHONES"' phones had the whole message, 0 did not' "$RAW/$PRE-fanout.txt")" -eq $((3 * RUNS)) ]
  grep -q 'PUBLISH khoya-paaya: '"$PHONES"' subscribers; the message is 30765 bytes, made once and shared' "$RAW/$PRE-fanout.txt"
  grep -q 'over the hard limit\|at or over the hard limit' "$RAW/$PRE-slow.txt"
  grep -q 'over the soft limit of 8388608 for 60' "$RAW/$PRE-slow.txt"
  [ "$(grep -c 'the slow phone was cut off' "$RAW/$PRE-slow.txt")" -eq 4 ]
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  grep -q '^§10' "$RAW/$CH-byhand.txt"
fi
if [ $OS = vm ] && [ -z "$ONLY" ]; then
  [ "$(grep -c '^threads that wrote to a TCP line: 1$' "$RAW/$PRE-strace.txt")" -eq 2 ]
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
if pgrep -x redis-server >/dev/null 2>&1 && [ $OS = vm ]; then echo "$CH: a redis-server is still running" >&2; exit 1; fi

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
  grep -q '^redis, PUBLISH, requests a second' "$RAW/$CH-vm-bench.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
