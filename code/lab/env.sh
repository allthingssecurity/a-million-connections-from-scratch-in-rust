# Settings shared by the lab scripts and the chapters' run.sh files. Every
# value can be overridden from the environment, so you never need to edit
# this file:
#   PORT_HTTP=2385 sh code/ch09-http/run.sh
# Nothing here is secret. Chapter 1 needs none of this (WRITERS.md): a
# reader there has only Rust and a terminal.
#
# Scripts source this file; a reader never does. Every command the book
# shows the reader names its tool by its full path in the checkout
# (WRITERS.md, "Commands in the text").

# The book's root, whichever folder a script is called from (code/lab/,
# code/tools/ or code/chNN-slug/: all two levels below the root).
# bash sets BASH_SOURCE when sourced; zsh and dash set $0 to the script that
# sources this file, which lives two levels below the root too.
_env_here=${BASH_SOURCE:-$0}
BOOK=${BOOK:-$(cd "$(dirname "$_env_here")/../.." && pwd)}
CODE=${CODE:-$BOOK/code}
RESULTS=${RESULTS:-$BOOK/results}
CACHE=${CACHE:-$BOOK/code/lab/cache}     # downloads (not in git)
OUT=${OUT:-$BOOK/code/lab/out}           # scratch files made by run.sh (not in git)
CLIENTS=${CLIENTS:-$BOOK/code/lab/clients}   # redis-cli and psql built without Homebrew (setup.sh clients)
# A writer's git worktree has no downloads of its own (cache/, clients/):
# _lab NAME then names the main checkout's lab folder. In a normal checkout,
# and in a ZIP download with no .git at all (git fails, `|| true` keeps
# going), it always answers $BOOK/code/lab.
_lab() {
  if [ ! -e "$BOOK/code/lab/$1" ]; then
    _git_common=$(git -C "$BOOK" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)
    _main_lab=${_git_common%/.git}/code/lab
    if [ -n "$_git_common" ] && [ -e "$_main_lab/$1" ]; then echo "$_main_lab"; return; fi
  fi
  echo "$BOOK/code/lab"
}
# One shared build folder for the whole book (code/.cargo/config.toml names
# the same place). In a writer's worktree it is the main checkout's target/.
_main_root() {
  _git_common=$(git -C "$BOOK" rev-parse --path-format=absolute --git-common-dir 2>/dev/null || true)
  if [ -n "$_git_common" ]; then echo "${_git_common%/.git}"; else echo "$BOOK"; fi
}
CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$(_main_root)/target}
export CARGO_TARGET_DIR

# --- Pinned versions (research/lab-probe.md, run 2026-12-14) ---
RUST=${RUST:-1.100.1}                    # same as code/rust-toolchain.toml (stable)
LIMA_VERSION=${LIMA_VERSION:-2.2.0}      # limactl --version on the Mac
PYTHON_MIN=${PYTHON_MIN:-3.9}            # python3 for byhand.py (standard library only; Apple ships 3.9)

# --- The referees' clients on the Mac (OUTLINE.md, Decisions) ---
# curl comes with macOS. redis-cli and psql come from Homebrew
# (`brew install redis libpq`) or, with no Homebrew and no admin rights,
# from their source archives, built into code/lab/clients/ by
# `sh code/lab/setup.sh clients` (Before you start). The text quotes the
# versions below; outputs that depend on a version name it.
REDIS_VERSION=${REDIS_VERSION:-8.12.2}
REDIS_URL=${REDIS_URL:-https://download.redis.io/releases/redis-$REDIS_VERSION.tar.gz}
REDIS_SHA256=${REDIS_SHA256:-4e8d8d5d9922eff2357a1c091bf1dc88438c3cded5dd1a826b38d0a8dd667c00}   # redis/redis-hashes README
PG_VERSION=${PG_VERSION:-19.0}
PG_URL=${PG_URL:-https://ftp.postgresql.org/pub/source/v$PG_VERSION/postgresql-$PG_VERSION.tar.bz2}
PG_SHA256=${PG_SHA256:-a89fd70efbad6a08c7dbed8d4872e3af30170d9e5ca9dc7906523be95b4e692d}         # postgresql-19.0.tar.bz2.sha256 on ftp.postgresql.org

# --- The network on the Mac ---
# Every server the book starts on the Mac listens on 127.0.0.1 only (never
# 0.0.0.0, so the Mac's firewall never asks), on one port from this block.
# The lab probe used 2300-2370 on the Mac and found them free
# (research/lab-probe.md §1.2).
PARTY_HOST=${PARTY_HOST:-127.0.0.1}
PORT_FIRST=${PORT_FIRST:-2300}
PORT_LAST=${PORT_LAST:-2399}
PORT_ECHO=${PORT_ECHO:-2300}             # chapters 1-8: the echo servers (one caller, then many)
PORT_ECHO_EXTRA_FIRST=${PORT_ECHO_EXTRA_FIRST:-2320}   # extra listening ports for the Mac's
PORT_ECHO_EXTRA_LAST=${PORT_ECHO_EXTRA_LAST:-2327}     # 10,000-connection runs (lab-probe §1.2: 8 ports)
PORT_HTTP=${PORT_HTTP:-2380}             # chapter 9: mela's HTTP/1.1 server
PORT_BROKER=${PORT_BROKER:-2379}         # chapter 10: the broker that speaks Redis's protocol (RESP)
PORT_DB=${PORT_DB:-2354}                 # chapter 11: the tiny database that speaks PostgreSQL's protocol
PORT_SPARE=${PORT_SPARE:-2390}           # spare for a referee or a second server

# --- Connection counts (research/lab-probe.md §0, §1.2) ---
# On the Mac, a run goes up to 10,000 connections: the author's Mac connected
# fast up to about 10,000 and crawled after that (likely its network-filter
# software, unconfirmed), and one process stops at kern.maxfilesperproc
# (184,320). Everything above 10,000 runs in the lab VM.
MAC_MAX_CONNS=${MAC_MAX_CONNS:-10000}

# --- The lab VM: mela-lab, one Lima VM (Ubuntu 26.04), from chapter 4 ---
# Made with `sh code/lab/setup.sh vm` (linux-box.sh create), kept until the
# book is done, stopped when idle, deleted at the end. 8 CPUs, 16 GiB and
# 20 GiB of disk: the lab probe held a million connections in a VM of this
# size, with ~9.2 GB of RAM at the peak (research/lab-probe.md §7).
# No guest port is forwarded to the Mac: nothing in the VM listens beyond it.
LIMACTL=${LIMACTL:-$(command -v limactl || echo limactl)}
BOX=${BOX:-mela-lab}                     # linux-box.sh acts on this name and no other
BOX_CPUS=${BOX_CPUS:-8}
BOX_MEMORY=${BOX_MEMORY:-16}             # GiB
BOX_DISK=${BOX_DISK:-20}                 # GiB: the probe's VM used 4.4 GB of 19
BOX_TEMPLATE=${BOX_TEMPLATE:-template:ubuntu-26.04}
# Inside the VM (research/lab-probe.md §2.2): the limits a million
# connections need. One machine holding both ends needs 2,000,000 open files
# (a million in the client, a million in the server), so each run raises its
# own limit with `sudo prlimit --nofile=$BOX_NOFILE:$BOX_NOFILE --pid $$`;
# an ordinary process stops at Ubuntu's hard limit of 524,288.
BOX_NOFILE=${BOX_NOFILE:-2100000}
BOX_PORT_RANGE=${BOX_PORT_RANGE:-1024 65535}   # net.ipv4.ip_local_port_range (Ubuntu's: 32768 60999)
BOX_SOMAXCONN=${BOX_SOMAXCONN:-65535}          # net.core.somaxconn and tcp_max_syn_backlog (Ubuntu's: 4096, 1024)
BOX_SERVER_PORT=${BOX_SERVER_PORT:-10000}      # the VM's servers: 10000 + n, as in the probe
BOX_SOURCE_IPS=${BOX_SOURCE_IPS:-64}           # 127.1.0.x client addresses for a million (all of 127/8 is local on Linux)
# Never these: the author's other Lima instance. linux-box.sh refuses any
# name but mela-lab anyway.
BOX_NEVER=${BOX_NEVER:-vmm}

# --- Timing (STYLE.md, Numbers) ---
# Every measured number is printed with this warning in its results file:
# times and rates depend on the machine, what else it runs, and the VM.
TIMING_WARNING=${TIMING_WARNING:-"timing: measured on one machine with other programs running; a reader's numbers will differ"}

# --- The book's public repository (build.py's REPO; chapter headers link it) ---
REPO=${REPO:-https://github.com/allthingssecurity/a-million-connections-from-scratch-in-rust}
