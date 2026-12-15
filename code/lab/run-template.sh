#!/bin/sh
# The pattern every chapter's run.sh follows (WRITERS.md, "run.sh"). Copy it
# to code/chNN-slug/run.sh, set CH, and replace the runs in the middle with
# the chapter's own. Each run.sh:
#   - builds mela and the chapter's programs (release, niced, 2 jobs, the
#     shared scale-book/target) so the Mac stays responsive;
#   - reruns byhand.py --answers and every run the chapter quotes, each into
#     results/raw/chNN-NAME.txt under a header: the command as the chapter
#     writes it; the machine, Rust and the date; and, for a run that
#     measures time, memory or a rate, the timing warning (env.sh,
#     TIMING_WARNING) with the number of runs;
#   - starts its servers on 127.0.0.1, ports 2300-2399 (env.sh), and stops
#     them, even when it fails (a trap);
#   - runs the VM part through `linux-box.sh run` where the chapter has one;
#   - checks the deterministic facts in those files (grep -q): a byte count,
#     a reply, a referee's answer, so a run.sh that finishes means the
#     chapter's facts still hold. Timings are recorded, never checked
#     against a fixed number;
#   - refuses a results file that names the home folder, the login or the
#     host, and leaves nothing listening on 2300-2399.
# As written here it is a smoke test of the Mac side of the lab:
#   sh code/lab/run-template.sh          (writes results/raw/ch00-*.txt)
#   RESULTS=/some/scratch sh code/lab/run-template.sh
set -e
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/../lab/env.sh"
CH=${CH:-ch00}
RAW=$RESULTS/raw
mkdir -p "$RAW" "$OUT/$CH"
cd "$CODE"

busy() { lsof -nP -iTCP:"$PORT_FIRST-$PORT_LAST" -sTCP:LISTEN >/dev/null 2>&1; }
PIDS=
cleanup() {
  for p in $PIDS; do kill "$p" 2>/dev/null || true; done
}
trap cleanup EXIT
trap 'cleanup; exit 1' INT TERM
for _ in 1 2 3 4 5 6 7 8 9 10; do busy || break; sleep 1; done
if busy; then echo "$CH: a port in $PORT_FIRST-$PORT_LAST is busy" >&2; exit 1; fi

nice -n 19 cargo build -q --release -j 2
machine() {
  if command -v sw_vers >/dev/null; then
    echo "macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string)"
  else
    echo "$(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m)"
  fi
}
# header COMMAND [timed]: the two-line header, and the timing warning for a
# run whose numbers are times, rates or memory.
header() {
  echo "# $1"
  echo "# $(machine), $(rustc --version), $(date -u +%Y-%m-%d)"
  [ "${2:-}" = timed ] && echo "# $TIMING_WARNING" || true
}
# client NAME: the referee's client that setup.sh clients built (the versions
# env.sh pins, which the book quotes), or else the one on PATH.
client() {
  for p in "$CLIENTS/bin/$1" "$CLIENTS/pg/bin/$1"; do [ -x "$p" ] && { echo "$p"; return; }; done
  command -v "$1" 2>/dev/null
}

# --- the chapter's runs (replace these) ---
{ header "cargo test -q (in code/)"
  nice -n 19 cargo test -q -j 2 2>&1 | grep '^test result:'; } >"$RAW/$CH-test.txt"
{ header "curl --version; redis-cli --version; psql --version"
  curl --version | head -n 1 | cut -d ' ' -f 1-2
  if r=$(client redis-cli); then "$r" --version; else echo "redis-cli: not installed"; fi
  if p=$(client psql); then "$p" --version; else echo "psql: not installed"; fi
} >"$RAW/$CH-clients.txt"
# A server the chapter starts goes in the background, on 127.0.0.1, and
# its pid into PIDS, so the trap stops it:
#   "$CARGO_TARGET_DIR/release/chNN-server" --port "$PORT_ECHO" & PIDS="$PIDS $!"
# A timed run says so in its header:
#   { header "cargo run -q --release --bin chNN-load -- 1000" timed; ...; } >"$RAW/$CH-load.txt"
# A chapter's byhand.py prints its answers only with --answers:
# { header "python3 code/chNN-slug/byhand.py --answers ($(python3 --version))"
#   python3 "$HERE/byhand.py" --answers; } >"$RAW/$CH-byhand.txt"

# --- the checks: the facts the chapter quotes are still there ---
grep -q '^test result: ok\.' "$RAW/$CH-test.txt"
grep -q '^curl ' "$RAW/$CH-clients.txt"
# No home folder, login name or host name in a results file.
for f in "$RAW/$CH"-*.txt; do
  if grep -q -e "$HOME" -e "$(id -un)" -e "$(hostname -s)" "$f"; then
    echo "$CH: $f names the home folder, the login or the host" >&2
    exit 1
  fi
done
cleanup
PIDS=
if busy; then echo "$CH: a server is still listening" >&2; exit 1; fi
echo "$CH: all runs match the book (results/raw/$CH-*.txt)"
