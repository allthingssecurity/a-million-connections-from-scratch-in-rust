#!/bin/sh
# Chapter 9, "An HTTP/1.1 server": reruns every run the chapter quotes,
# each into results/raw/ch09-NAME.txt (the lab VM's into
# results/raw/ch09-vm-NAME.txt), and checks the facts that do not change
# from machine to machine. For the author and the verifiers; a reader's
# commands are in README.md.
#   sh code/ch09-http/run.sh        the Mac, then the lab VM
#   (a quick pass: RUNS=1; one step again: ONLY=drip)
#   sh code/ch09-http/run.sh mac    the Mac only
#   sh code/ch09-http/run.sh vm     inside the lab VM (the Mac part runs it
#                                   there with linux-box.sh run)
# Follows code/lab/run-template.sh. Builds niced with 2 jobs, starts every
# server on 127.0.0.1 (the Mac: mela http on 2380, chapter 8's desk on
# 2300; the VM: mela http on 10000, nginx on 10080) and stops it, even when
# a step fails (the trap). The Mac's runs without keep-alive take 5,000 of
# its ports each; before each, rest until the Mac's ports are free again
# (chapter 4). The VM part needs nginx and wrk (inside-lab-vm-setup.sh
# web). About 8 minutes on the Mac and 6 in the VM.
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=ch09
SLUG=ch09-http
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
    OS=mac PORT=$PORT_HTTP PRE=$CH ;;
  Linux)
    [ "$PART" = vm ] || { echo "$CH: on Linux, run.sh vm" >&2; exit 1; }
    OS=vm PORT=$BOX_SERVER_PORT PRE=$CH-vm NGINX_PORT=10080 ;;
  *) echo "$CH: macOS or Linux only" >&2; exit 1 ;;
esac
URL=http://127.0.0.1:$PORT

busy() {
  if [ $OS = mac ]; then
    lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1
  else
    ss -Htln "( sport = :$PORT or sport = :${NGINX_PORT:-0} )" | grep -q .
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
MELA=$CARGO_TARGET_DIR/release/mela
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
run_bg() {
  "$@" >"$SCRATCH/server.log" 2>&1 &
  SERVER=$!
  PIDS="$PIDS $SERVER"
}
# web ARGS...: mela http in the background, its log in $SCRATCH/server.log.
web() {
  free_port "$PORT"
  : >"$SCRATCH/server.log"
  run_bg "$MELA" http --port "$PORT" "$@"
  wait_for "$SCRATCH/server.log" underneath
}
stop_server() {
  for kid in $(pgrep -P "$SERVER"); do kill -INT "$kid" 2>/dev/null || true; done
  kill "$SERVER" 2>/dev/null || true
  wait "$SERVER" 2>/dev/null || true
  PIDS=
}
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
tidy() { sed -e "s|$CODE/|code/|g" -e "s/from 127\.0\.0\.1:[0-9][0-9]*/from 127.0.0.1:PORT/g"; }
if [ $OS = mac ]; then ulimit -n 20000; else ulimit -n 250000; fi
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }

# --- the opening: curl against chapter 8's desk ---
desk8() {
  want desk8 || return 0
  [ $OS = mac ] || return 0
  free_port "$PORT_ECHO"
  : >"$SCRATCH/server.log"
  run_bg "$MELA" desk --port "$PORT_ECHO" --show
  wait_for "$SCRATCH/server.log" underneath
  { header "mela desk --show (chapter 8); curl -v http://127.0.0.1:$PORT_ECHO/"
    curl -v "http://127.0.0.1:$PORT_ECHO/" 2>&1 | grep -v -e '^\* *Trying' || true
    sleep 0.3
    echo "== the desk's log"
    tidy <"$SCRATCH/server.log"
  } >"$RAW/$PRE-desk8.txt"
  stop_server
}

# --- 9.4 and 9.5: curl -v against mela http: the page, the notices, a
# notice posted with a length and one posted in chunks ---
curls() {
  want curl || return 0
  web
  { header "mela http; curl -v $URL/ (and /notices, and two POSTs)"
    curl -sv "$URL/" 2>&1 | grep -v '^\* *Trying'
    echo "== curl -v $URL/notices"
    curl -sv "$URL/notices" 2>&1 | grep -v '^\* *Trying'
    echo "== curl -d '...' $URL/notices (a length)"
    curl -sv -d 'Boy, 8 years, blue shirt, near pontoon bridge 2. Father at sector 4.' "$URL/notices" 2>&1 |
      grep -e '^> POST' -e '^> Content-Length' -e '^< HTTP' -e '^{'
    echo "== curl -H 'Transfer-Encoding: chunked' --data-binary '...' $URL/notices (chunks)"
    curl -sv -H 'Transfer-Encoding: chunked' --data-binary 'Old man, white kurta, hearing aid, ghat 5.' "$URL/notices" 2>&1 |
      grep -e '^> POST' -e '^> Transfer-Encoding' -e '^< HTTP' -e '^{'
    echo "== curl -s $URL/notices"
    curl -s "$URL/notices"
    echo "== curl -s $URL/gudiya.photo | wc -c"
    curl -s "$URL/gudiya.photo" | wc -c | tr -d ' '
    echo "== curl -s $URL/gudiya.photo | cmp - ch09-http/www/gudiya.photo"
    curl -s "$URL/gudiya.photo" | cmp - ch09-http/www/gudiya.photo && echo "the same 30720 bytes"
    echo "== curl -s -o /dev/null -w '%{http_code}' $URL/../mela/Cargo.toml (curl leaves .. alone with --path-as-is)"
    curl -s --path-as-is -o /dev/null -w '%{http_code}\n' "$URL/../mela/Cargo.toml"
    echo "== curl -s -X DELETE $URL/notices"
    curl -s -i -X DELETE "$URL/notices" | tr -d '\r' | grep -e '^HTTP' -e '^Allow' -e '^405'
    sleep 1.2
    echo "== the server's last report"
    grep 'phones on the line' "$SCRATCH/server.log" | tail -n 1
  } | tidy >"$RAW/$PRE-curl.txt"
  stop_server
}

# --- 9.5 and 9.6: one phone in slow motion: three requests in one write
# (pipelined), the photo last, with --sndbuf 8192 ---
slow() {
  want slow || return 0
  web --sndbuf 8192 --show
  { header "mela http --sndbuf 8192 --show; three requests in one write with nc, the last with Connection: close"
    printf 'GET / HTTP/1.1\r\nHost: s\r\n\r\nGET /notices HTTP/1.1\r\nHost: s\r\n\r\nGET /gudiya.photo HTTP/1.1\r\nHost: s\r\nConnection: close\r\n\r\n' >"$SCRATCH/three"
    echo "the three requests: $(wc -c <"$SCRATCH/three" | tr -d ' ') bytes"
    nc 127.0.0.1 "$PORT" <"$SCRATCH/three" >"$SCRATCH/back"
    echo "came back: $(wc -c <"$SCRATCH/back" | tr -d ' ') bytes; the status lines and lengths, in order:"
    LC_ALL=C tr -d '\r' <"$SCRATCH/back" | grep -a -e '^HTTP/1.1' -e '^Content-Length' -e '^Transfer-Encoding' -e '^Connection'
    sleep 0.3
    echo "== the server's log"
    tidy <"$SCRATCH/server.log" | grep -v 'phones on the line'
  } >"$RAW/$PRE-slow.txt"
  stop_server
}

# --- 9.3: what mela does with bad input: each refused, and only that
# phone's line closed; the tests ---
bad() {
  want bad || return 0
  web
  { header "mela http; nc with a bad request while curl's line stays open; curl -H 'Cookie: (9,000 bytes)'"
    python3 - "$PORT" <<'EOF'
import socket, sys, time
port = int(sys.argv[1])
good = socket.create_connection(("127.0.0.1", port))
ask = b"GET /notices HTTP/1.1\r\nHost: s\r\n\r\n"
good.sendall(ask)
first = good.recv(65536)
print("a good phone, request 1:", first.split(b"\r\n")[0].decode())
for wire in [b"GET / HTTP/1.1\r\nHost : s\r\n\r\n", b"GET / HTTP/1.1\r\n\r\n",
             b"GET / HTTP/2.0\r\nHost: s\r\n\r\n", b"\x16\x03\x01\x02\x00\x01\x00\x01\xfc\x03\x03\r\n\r\n"]:
    bad = socket.create_connection(("127.0.0.1", port))
    bad.sendall(wire)
    back = b""
    while True:
        b = bad.recv(65536)
        if not b:
            break
        back += b
    line = back.split(b"\r\n")[0].decode()
    print(f"a bad phone sent {wire[:24]!r}: {line}; then the server hung up")
time.sleep(0.2)
good.sendall(ask)
second = good.recv(65536)
print("the good phone, request 2, on the same line:", second.split(b"\r\n")[0].decode())
EOF
    echo "== curl -s -o /dev/null -w '%{http_code}' -H 'Cookie: (9,000 bytes)' $URL/"
    curl -s -o /dev/null -w '%{http_code}\n' -H "Cookie: $(python3 -c 'print("a" * 9000)')" "$URL/"
    sleep 1.2
    echo "== the server's log"
    grep -e 'hanging up' -e 'phones on the line' "$SCRATCH/server.log" | tidy
  } >"$RAW/$PRE-bad.txt"
  stop_server
  { header "cargo test -q --lib http (in code/)"
    nice -n 19 cargo test -j 2 --release --lib -- http:: 2>/dev/null | grep -E '^test (http::|result)'
  } >"$RAW/$PRE-test.txt"
}

# --- 9.6, the Mac: ab with and without keep-alive, the photo ---
ab_runs() {
  want ab || return 0
  [ $OS = mac ] || return 0
  { header "mela http; ab -k -n 50000 -c 100 $URL/gudiya.photo, and ab -n 5000 -c 100 (no -k) ($(ab -V | head -n 1))" timed
    for k in -k none; do
      : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"
      for r in $(seq 1 "$RUNS"); do
        if [ $k = -k ]; then room 100; set -- -k -n 50000; else room 5000; set -- -n 5000; fi
        web
        nice -n 5 ab -q "$@" -c 100 "$URL/gudiya.photo" >"$SCRATCH/ab.txt" 2>&1
        stop_server
        rate=$(awk '/^Requests per second/ {print $4}' "$SCRATCH/ab.txt")
        p50=$(awk '$1 == "50%" {print $2}' "$SCRATCH/ab.txt")
        p99=$(awk '$1 == "99%" {print $2}' "$SCRATCH/ab.txt")
        failed=$(awk '/^Failed requests/ {print $3}' "$SCRATCH/ab.txt")
        kept=$(awk '/^Keep-Alive requests/ {print $3}' "$SCRATCH/ab.txt")
        echo "ab $([ $k = -k ] && echo '-k' || echo 'without -k'), run $r: $rate requests a second; median $p50 ms, 99% within $p99 ms; failed $failed; kept alive: ${kept:-0}"
        echo "$rate" >>"$SCRATCH/rate"; echo "$p50" >>"$SCRATCH/p50"; echo "$p99" >>"$SCRATCH/p99"
      done
      w=$([ $k = -k ] && echo 'ab -k' || echo 'ab without -k')
      all_runs "$SCRATCH/rate" "$w, requests a second" "a second"
      all_runs "$SCRATCH/p50" "$w, median time" ms
      all_runs "$SCRATCH/p99" "$w, 99% within" ms
    done
  } >"$RAW/$PRE-ab.txt"
}

# --- 9.7: slowloris. A byte a minute against the idle timeout; then
# 1,000 phones, a byte every 5 s, against the idle timeout alone and then
# with the head's deadline ---
drips() {
  want drip || return 0
  { header "mela http --idle 10 [--header-time 10]; mela drip --phones N --every MS --for S; the server's report" timed
    echo "== mela http --idle 10; mela drip --every 60000 --for 30 (a byte a minute)"
    web --idle 10
    "$MELA" drip --port "$PORT" --phones 1 --every 60000 --for 30
    stop_server
    echo "== mela http --idle 10; mela drip --phones 1000 --every 5000 --for 40"
    room 1000
    web --idle 10
    "$MELA" drip --port "$PORT" --phones 1000 --every 5000 --for 40
    grep 'phones on the line' "$SCRATCH/server.log" | tail -n 1 | tidy
    stop_server
    echo "== mela http --idle 10 --header-time 10; mela drip --phones 1000 --every 5000 --for 40"
    room 1000
    web --idle 10 --header-time 10
    "$MELA" drip --port "$PORT" --phones 1000 --every 5000 --for 40
    sleep 1.2
    grep 'phones on the line' "$SCRATCH/server.log" | tail -n 1 | tidy
    stop_server
  } >"$RAW/$PRE-drip.txt"
}

# --- 9.8, the VM: the referee: nginx and mela, the same photo, wrk with
# 100 and 1,000 connections, keep-alive (wrk's way), 10 s ---
# cpu PID: the CPU time the process has used so far, in seconds (all its
# threads: utime + stime, /proc/PID/stat, in clock ticks of 1/100 s).
cpu() { awk '{printf "%.2f\n", ($14 + $15) / 100}' "/proc/$1/stat"; }
referee() {
  want referee || return 0
  [ $OS = vm ] || return 0
  mkdir -p ch09-http/tmp
  { header "wrk -t 4 -c N -d 10s --latency http://127.0.0.1:P/gudiya.photo; mela http --port $PORT; nginx -p ch09-http/ -c nginx.conf -e stderr (port $NGINX_PORT); $(wrk -v 2>&1 | head -n 1 | cut -d ' ' -f 1-2); $(nginx -v 2>&1)" timed
    for conns in 100 1000; do
      for who in mela nginx; do
        : >"$SCRATCH/rate"; : >"$SCRATCH/p50"; : >"$SCRATCH/p99"; : >"$SCRATCH/cpu"
        for r in $(seq 1 "$RUNS"); do
          if [ $who = mela ]; then
            web; p=$PORT; pid=$SERVER
          else
            free_port "$NGINX_PORT"
            : >"$SCRATCH/server.log"
            run_bg nginx -p "$CODE/ch09-http/" -c nginx.conf -e stderr
            p=$NGINX_PORT
            i=0
            until curl -s -o /dev/null "http://127.0.0.1:$p/"; do
              i=$((i + 1)); [ $i -le 100 ] || { echo "$CH: nginx did not start" >&2; cat "$SCRATCH/server.log" >&2; exit 1; }
              sleep 0.1
            done
            pid=$(pgrep -P "$SERVER" | head -n 1)
          fi
          [ "$(curl -s "http://127.0.0.1:$p/gudiya.photo" | wc -c)" -eq 30720 ]
          before=$(cpu "$pid")
          wrk -t 4 -c "$conns" -d 10s --latency "http://127.0.0.1:$p/gudiya.photo" >"$SCRATCH/wrk.txt"
          used=$(awk -v a="$(cpu "$pid")" -v b="$before" 'BEGIN {printf "%.2f", a - b}')
          stop_server
          rate=$(awk '/^Requests\/sec/ {print $2}' "$SCRATCH/wrk.txt")
          p50=$(awk '$1 == "50%" {print $2}' "$SCRATCH/wrk.txt")
          p99=$(awk '$1 == "99%" {print $2}' "$SCRATCH/wrk.txt")
          errors=$(grep -c -e '^ *Socket errors' -e 'Non-2xx' "$SCRATCH/wrk.txt" || true)
          ms() { echo "$1" | awk '/ms$/ {sub("ms", ""); print; next} /us$/ {sub("us", ""); print $0 / 1000; next} /s$/ {sub("s", ""); print $0 * 1000}'; }
          echo "$who, $conns connections, run $r: $rate requests a second; median $(ms "$p50") ms, 99% within $(ms "$p99") ms; the server used $used CPU-seconds in 10 s; error lines: $errors"
          echo "$rate" >>"$SCRATCH/rate"; ms "$p50" >>"$SCRATCH/p50"; ms "$p99" >>"$SCRATCH/p99"; echo "$used" >>"$SCRATCH/cpu"
          sleep 2
        done
        all_runs "$SCRATCH/rate" "$who, $conns connections, requests a second" "a second"
        all_runs "$SCRATCH/p50" "$who, $conns connections, median time" ms
        all_runs "$SCRATCH/p99" "$who, $conns connections, 99% within" ms
        all_runs "$SCRATCH/cpu" "$who, $conns connections, CPU-seconds in 10 s" s
      done
    done
  } >"$RAW/$PRE-referee.txt"
  { header "nginx -V; the config the referee ran with"
    nginx -V 2>&1 | head -n 1
    grep -v '^#' ch09-http/nginx.conf | grep .
  } >"$RAW/$PRE-nginx.txt"
}

if [ $OS = mac ]; then
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$CH-version.txt"
  desk8
  curls
  slow
  bad
  drips
  ab_runs
  want byhand && { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
else
  want version && { header "mela --version"; "$MELA" --version; } >"$RAW/$PRE-version.txt"
  bad
  slow
  referee
fi

# --- the checks: the facts the chapter quotes that do not change ---
if [ -z "$ONLY" ]; then
  grep -q '^mela 0\.9\.0$' "$RAW/$PRE-version.txt"
  grep -q '^test result: ok\. 12 passed' "$RAW/$PRE-test.txt"
  grep -q '^the three requests: 119 bytes$' "$RAW/$PRE-slow.txt"
  grep -q 'request 3: GET /gudiya.photo HTTP/1.1, 2 headers, head 58 bytes' "$RAW/$PRE-slow.txt"
  grep -q 'back from the back room: 30720 bytes' "$RAW/$PRE-slow.txt"
  grep -q 'hung up: Connection: close, reply sent' "$RAW/$PRE-slow.txt"
  [ "$(grep -c '^HTTP/1.1 200 OK' "$RAW/$PRE-slow.txt")" -eq 3 ]
  grep -q 'Host : s.*400 Bad Request; then the server hung up' "$RAW/$PRE-bad.txt"
  grep -q 'HTTP/2.0.*505 HTTP Version Not Supported' "$RAW/$PRE-bad.txt"
  grep -q '^the good phone, request 2, on the same line: HTTP/1.1 200 OK' "$RAW/$PRE-bad.txt"
  grep -q '^431$' "$RAW/$PRE-bad.txt"
fi
if [ $OS = mac ] && [ -z "$ONLY" ]; then
  # --sndbuf 8192: the Mac's kernel keeps it as given (Linux doubles it,
  # chapter 5), so the photo goes out 8,192 bytes a write.
  grep -q 'write -> 8192 bytes' "$RAW/$PRE-slow.txt"
  grep -q 'Empty reply from server' "$RAW/$CH-desk8.txt"
  grep -q '^< Content-Length: 394' "$RAW/$CH-curl.txt"
  grep -q '^< Transfer-Encoding: chunked' "$RAW/$CH-curl.txt"
  grep -q '"id":3,"notice":"Old man' "$RAW/$CH-curl.txt"
  grep -q '^the same 30720 bytes$' "$RAW/$CH-curl.txt"
  grep -q '^404$' "$RAW/$CH-curl.txt"
  grep -q '^Allow: GET, HEAD, POST' "$RAW/$CH-curl.txt"
  # A byte a minute: closed by the idle timeout; a byte every 5 s: held
  # by it, and closed by the head's deadline with a 408.
  grep -q '1 hung up on by the server' "$RAW/$CH-drip.txt"
  grep -q '1000 connected, 0 refused; 0 hung up on by the server.*1000 still on the line' "$RAW/$CH-drip.txt"
  grep -q '1000 hung up on by the server (1000 of them sent a reply first: 408 Request Timeout)' "$RAW/$CH-drip.txt"
  [ "$(grep -c 'run .*failed 0' "$RAW/$CH-ab.txt")" -eq $((2 * RUNS)) ]
  grep -q '^§9' "$RAW/$CH-byhand.txt"
fi
if [ $OS = vm ] && [ -z "$ONLY" ]; then
  [ "$(grep -c 'connections, run .*error lines: 0$' "$RAW/$PRE-referee.txt")" -eq $((4 * RUNS)) ]
  grep -q 'worker_processes 1;' "$RAW/$PRE-nginx.txt"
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
  grep -q 'nginx, 1000 connections, requests a second' "$RAW/$CH-vm-referee.txt"
  # byhand.py again, now with the VM's numbers too.
  { header "python3 code/$SLUG/byhand.py --answers ($(python3 --version))"
    python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"
  grep -q '^-- answers --$' "$RAW/$CH-byhand.txt"
fi
echo "$CH: all runs match the book (results/raw/$PRE-*.txt)"
