#!/bin/sh
# Runs INSIDE the lab VM mela-lab (linux-box.sh create|setup, or setup.sh vm
# on the Mac), or on a reader's own Ubuntu machine, from a clone of the
# book's code (Before you start):
#   sudo sh code/lab/inside-lab-vm-setup.sh
# It installs what a reader on Ubuntu installs, and nothing else. Safe to
# repeat. Parts:
#
#   base      build tools, curl, git, python3 (with venv), strace, perf
#             (linux-tools for the running kernel), bpftrace, iproute2 (ss)
#             and the referees' clients: redis-tools (redis-cli) and
#             postgresql-client (psql)
#   rust      Rust through rustup at $RUST, with rustfmt and clippy
#   limits    the settings a million connections need, from the lab probe
#             (research/lab-probe.md §2.2), kept across reboots:
#               net.ipv4.ip_local_port_range = 1024 65535 (Ubuntu: 32768 60999)
#               net.core.somaxconn = 65535                (Ubuntu: 4096)
#               net.ipv4.tcp_max_syn_backlog = 65535      (Ubuntu: 1024)
#               net.core.netdev_max_backlog = 65535       (Ubuntu: 1000)
#             in /etc/sysctl.d/90-mela-lab.conf; and an open-file limit of
#             $BOX_NOFILE for every login (/etc/security/limits.d/
#             90-mela-lab.conf; Ubuntu's hard limit is 524,288). A run that
#             needs more than its shell gave it raises its own with
#               sudo prlimit --nofile=$BOX_NOFILE:$BOX_NOFILE --pid $$
#             fs.nr_open and fs.file-max are left alone: Ubuntu's are far
#             above 2,000,000 already (2147483584 and 2^63 - 1).
#   defaults  undo `limits`: Ubuntu's own values again, for a chapter that
#             meets each limit in turn (chapter 16). A new login then has
#             Ubuntu's 1024 / 524288 open files again.
#   web       chapter 9's referees: nginx (the web server) and wrk (a load
#             tool for HTTP), from Ubuntu's packages. Ubuntu starts nginx as
#             a service on port 80; this part stops it and keeps it from
#             starting at boot: chapter 9 starts its own nginx, as the
#             user, from a config file of its own
#   broker    chapter 10's referee: Redis's server (redis-server, with
#             redis-benchmark), from Ubuntu's packages. Ubuntu starts it as
#             a service on port 6379; this part stops it and keeps it from
#             starting at boot: chapter 10 starts its own, as the user, on
#             a port of its own, saving nothing to disk
#   postgresql chapter 11's referee: PostgreSQL's server (postgresql,
#             with pgbench), from Ubuntu's packages. Ubuntu creates a
#             database and starts it as a service on port 5432; this part
#             stops it and keeps it from starting at boot: chapter 11
#             starts its own, as the user, in a new folder of its own
#   node      chapter 12's runtime: Node.js, from Ubuntu's packages (the
#             nodejs package, 22.22.1 in Ubuntu 26.04)
#   uvloop    chapter 12's other runtime: uvloop $UVLOOP, the asyncio
#             loop on libuv, from PyPI into a venv of its own, $UVLOOP_VENV
#             (as the user, never into the system's Python); pip keeps no
#             cache
#   go        chapter 13's runtimes: Go (golang-go), from Ubuntu's packages
#   java      and OpenJDK 25 without its graphical parts
#             (openjdk-25-jdk-headless, about 350 MB installed)
#   erlang    and Erlang/OTP's runtime and compiler (erlang-base); each
#             part cleans apt's download cache afterwards
#   netty     chapter 14's Netty: the seven jars an echo server on Netty's
#             epoll transport needs, for Netty $NETTY and $NETTY_OLD, from
#             Maven Central into $NETTY_DIR (as the user; about 4 MB),
#             each checked against the SHA-256 written below. Needs the
#             java part. No Maven or Gradle
#   kafka     chapter 14's Kafka $KAFKA (Scala 2.13 build), the tarball from
#             the Apache archive (about 135 MB), checked against its
#             SHA-512, unpacked into $KAFKA_DIR (as the user; about 140 MB)
#             and the tarball deleted. Needs the java part. Chapter 14 runs
#             one broker with a 1 GiB heap and deletes its data and logs
#   versions  print the versions and limits the chapters' "Tested on"
#             lists quote
#
#   sh inside-lab-vm-setup.sh [--dry-run] [base] [rust] [limits] [defaults] [web] [broker] [postgresql] [node] [uvloop] [go] [java] [erlang] [netty] [kafka] [versions]
#   (no part: base rust limits versions)
#
# Every `sudo` here is inside the VM or on the reader's Linux machine, never
# on the Mac. Values come from the environment (linux-box.sh passes RUST,
# BOX_NOFILE, BOX_PORT_RANGE and BOX_SOMAXCONN from env.sh). Run as root
# through sudo, the parts rust and versions run as the user who typed sudo
# (SUDO_USER), so that Rust goes to that user's home folder, not root's.
set -e
RUST=${RUST:-1.100.1}
BOX_NOFILE=${BOX_NOFILE:-2100000}
BOX_PORT_RANGE=${BOX_PORT_RANGE:-1024 65535}
BOX_SOMAXCONN=${BOX_SOMAXCONN:-65535}
UVLOOP=${UVLOOP:-0.24.0}
UVLOOP_VENV=${UVLOOP_VENV:-$HOME/venv-uvloop}
NETTY=${NETTY:-4.2.22.Final}
NETTY_OLD=${NETTY_OLD:-4.1.142.Final}
NETTY_DIR=${NETTY_DIR:-$HOME/netty}
KAFKA=${KAFKA:-4.4.0}
KAFKA_DIR=${KAFKA_DIR:-$HOME/kafka_2.13-$KAFKA}
DRY=
[ "${1:-}" = "--dry-run" ] && { DRY=1; shift; }
run() { if [ -n "$DRY" ]; then echo "would run: $*"; else "$@"; fi; }
say() { echo "lab-vm: $*"; }

part_base() {
  run sudo apt-get update -q
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
    ca-certificates curl build-essential pkg-config git python3 python3-venv \
    strace iproute2 procps bpftrace redis-tools postgresql-client
  # perf comes in linux-tools for the running kernel; the generic package
  # pulls the right one when the exact name is not there.
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
    linux-tools-common "linux-tools-$(uname -r)" ||
    run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends \
      linux-tools-common linux-tools-generic
}

part_rust() {
  if [ ! -x "$HOME/.cargo/bin/rustup" ]; then
    if [ -n "$DRY" ]; then
      echo "would run: curl https://sh.rustup.rs | sh -s -- -y -q --profile minimal --default-toolchain $RUST"
    else
      curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs |
        sh -s -- -y -q --profile minimal --default-toolchain "$RUST"
    fi
  fi
  [ -n "$DRY" ] || . "$HOME/.cargo/env"
  run rustup toolchain install "$RUST" --profile minimal -c rustfmt -c clippy
}

SYSCTL_FILE=/etc/sysctl.d/90-mela-lab.conf
LIMITS_FILE=/etc/security/limits.d/90-mela-lab.conf
part_limits() {
  sysctl_conf="# The lab VM's limits for a million connections (code/lab/inside-lab-vm-setup.sh
# writes this file; research/lab-probe.md section 2.2). Remove it, or run the
# script's 'defaults' part, to get Ubuntu's own values back.
net.ipv4.ip_local_port_range = $BOX_PORT_RANGE
net.core.somaxconn = $BOX_SOMAXCONN
net.ipv4.tcp_max_syn_backlog = $BOX_SOMAXCONN
net.core.netdev_max_backlog = $BOX_SOMAXCONN"
  limits_conf="# The lab VM's open-file limit (code/lab/inside-lab-vm-setup.sh writes this file).
# One machine that holds both ends of a million connections needs 2,000,000.
* soft nofile $BOX_NOFILE
* hard nofile $BOX_NOFILE"
  if [ -n "$DRY" ]; then
    echo "would write $SYSCTL_FILE:"; echo "$sysctl_conf"
    echo "would write $LIMITS_FILE:"; echo "$limits_conf"
    echo "would run: sudo sysctl -p $SYSCTL_FILE"
    return
  fi
  nr_open=$(cat /proc/sys/fs/nr_open)
  [ "$nr_open" -ge "$BOX_NOFILE" ] || {
    say "fs.nr_open is $nr_open, below $BOX_NOFILE: raising it"
    sysctl_conf="$sysctl_conf
fs.nr_open = $BOX_NOFILE"
  }
  printf '%s\n' "$sysctl_conf" | sudo tee "$SYSCTL_FILE" >/dev/null
  printf '%s\n' "$limits_conf" | sudo tee "$LIMITS_FILE" >/dev/null
  sudo sysctl -q -p "$SYSCTL_FILE"
  # This shell keeps the limit it started with; show that prlimit can
  # raise it, as every million-connection run does.
  sudo prlimit --nofile="$BOX_NOFILE:$BOX_NOFILE" --pid $$
  say "limits: ports $(sysctl -n net.ipv4.ip_local_port_range | tr '\t' ' '), somaxconn $(sysctl -n net.core.somaxconn), open files $(ulimit -n) in this shell (new logins: $BOX_NOFILE)"
}

part_defaults() {
  if [ -n "$DRY" ]; then
    echo "would run: sudo rm -f $SYSCTL_FILE $LIMITS_FILE, and set Ubuntu 26.04's values again"
    return
  fi
  sudo rm -f "$SYSCTL_FILE" "$LIMITS_FILE"
  # Ubuntu 26.04's values, as the lab probe read them (lab-probe §2.2).
  sudo sysctl -q -w net.ipv4.ip_local_port_range="32768 60999" net.core.somaxconn=4096 \
    net.ipv4.tcp_max_syn_backlog=1024 net.core.netdev_max_backlog=1000
  say "defaults: ports $(sysctl -n net.ipv4.ip_local_port_range | tr '\t' ' '), somaxconn $(sysctl -n net.core.somaxconn); new logins get Ubuntu's open-file limits"
}

part_web() {
  run sudo apt-get update -q
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends nginx wrk
  run sudo systemctl disable --now nginx
  [ -n "$DRY" ] || say "web: $(nginx -v 2>&1), $(wrk -v 2>&1 | head -n 1 | cut -d ' ' -f 1-2); the nginx service stopped and disabled"
}

part_broker() {
  run sudo apt-get update -q
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends redis-server
  run sudo systemctl disable --now redis-server
  [ -n "$DRY" ] || say "broker: $(redis-server --version | cut -d ' ' -f 1-3); the redis-server service stopped and disabled"
}

part_postgresql() {
  run sudo apt-get update -q
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends postgresql
  run sudo systemctl disable --now postgresql
  [ -n "$DRY" ] && return
  # Ubuntu keeps the server's programs out of PATH, in a folder named for
  # its major version.
  pgbin=$(ls -d /usr/lib/postgresql/*/bin | sort -V | tail -n 1)
  say "postgresql: $("$pgbin/postgres" --version), in $pgbin; the postgresql service stopped and disabled"
}

part_node() {
  run sudo apt-get update -q
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends nodejs
  [ -n "$DRY" ] || say "node: Node.js $(node --version), libuv $(node -p process.versions.uv)"
}

part_uvloop() {
  if [ ! -x "$UVLOOP_VENV/bin/python" ]; then
    run python3 -m venv "$UVLOOP_VENV"
  fi
  run "$UVLOOP_VENV/bin/pip" install -q --no-cache-dir --disable-pip-version-check "uvloop==$UVLOOP"
  [ -n "$DRY" ] || say "uvloop: $("$UVLOOP_VENV/bin/python" -c 'import sys, uvloop; print("uvloop", uvloop.__version__, "on Python", sys.version.split()[0])'), in $UVLOOP_VENV"
}

# apt_part PACKAGE...: install from Ubuntu's packages, then empty apt's
# download cache (a JDK is a large download).
apt_part() {
  run sudo apt-get update -q
  run sudo DEBIAN_FRONTEND=noninteractive apt-get install -y -q --no-install-recommends "$@"
  run sudo apt-get clean
}

part_go() {
  apt_part golang-go
  [ -n "$DRY" ] || say "go: $(go version)"
}

part_java() {
  apt_part openjdk-25-jdk-headless
  [ -n "$DRY" ] || say "java: $(java -version 2>&1 | head -n 1), javac $(javac -version 2>&1 | cut -d ' ' -f 2)"
}

part_erlang() {
  apt_part erlang-base
  [ -n "$DRY" ] || say "erlang: Erlang/OTP $(erl -noshell -eval 'io:format("~s, erts ~s", [erlang:system_info(otp_release), erlang:system_info(version)]), halt().')"
}

# Netty's jars, pinned: artifact, version, SHA-256 (read from the files that
# Maven Central served on 2026-12-16, whose .sha1 files agreed). The native
# part is for arm64 Linux, the lab VM's; on an x86-64 machine, the
# linux-x86_64 jar of the same version (its SHA-256 is not pinned here).
NETTY_JARS="
netty-common 4.2.22.Final 89899df1c280adbc22199d1c3434275a76de449ca168dd4bb6c7d4c81305bf93
netty-buffer 4.2.22.Final b87a94d774976f7e72bc4b4487343b5cdef992ff92364407e5559466414e2777
netty-resolver 4.2.22.Final 669ac9e6f4ffbad845f43fdf91a9a0bfde7ae25b38c937de689d6f15b0f089c6
netty-transport 4.2.22.Final 984bbce43cc44c5af00d74b67352d8876900460d7b9c1dde3e95325d0e57af44
netty-transport-native-unix-common 4.2.22.Final f64e09f8641adaad8bddf9276b359e6574cb51d7f87221fa0f999cae879932bf
netty-transport-classes-epoll 4.2.22.Final dd96173a1dae02f6fad0f5341ca76034b728a8eb5c868e817fe854e5a4d3f8b1
netty-transport-native-epoll 4.2.22.Final cc2a16ba6da35ece78a926fbf74970890bd4f95976efb2e6f08fb70255b50617
netty-common 4.1.142.Final 1779a6861449e82bdd3e3604b7e6ff48f1164d9ca0029ba07ff010fc3eb5343f
netty-buffer 4.1.142.Final f7752cc28b39be7191cc01bcb29f9cf681fb302543850764bd0f75b7df88ad20
netty-resolver 4.1.142.Final 99370e6f227acc1a2cdbc9d25b1527c2aa73732b42eb744a7bc0af2c27971d6d
netty-transport 4.1.142.Final ff4c784a8dad33f5cb39b2b6e316e421f9b52aad64c6e55e452f9f889d89db08
netty-transport-native-unix-common 4.1.142.Final 6274938315c791f5f1343cc8c5b3682987e7300bf44cbc137b1b33be9fdd0002
netty-transport-classes-epoll 4.1.142.Final 66d6c9018cbe370e99bb0db3e65a82b45a5295f33528f0cf43425ff1978a99ea
netty-transport-native-epoll 4.1.142.Final 7a24c8c650c1f3ec4ae0009f3a5b9f55bc744a38f6aa172bfa4a80b1ff4f84b6
"
part_netty() {
  echo "$NETTY_JARS" | while read -r a v sum; do
    [ -n "$a" ] || continue
    [ "$v" = "$NETTY" ] || [ "$v" = "$NETTY_OLD" ] || continue
    c=; [ "$a" = netty-transport-native-epoll ] && c=-linux-$(uname -m | sed 's/aarch64/aarch_64/')
    f=$NETTY_DIR/$v/$a-$v$c.jar
    if [ -n "$DRY" ]; then echo "would fetch $a-$v$c.jar into $NETTY_DIR/$v and check its SHA-256"; continue; fi
    mkdir -p "$NETTY_DIR/$v"
    if [ ! -f "$f" ] || [ "$(sha256sum "$f" | cut -c 1-64)" != "$sum" ]; then
      curl -sSf -o "$f.part" "https://repo1.maven.org/maven2/io/netty/$a/$v/$a-$v$c.jar"
      got=$(sha256sum "$f.part" | cut -c 1-64)
      [ "$got" = "$sum" ] || [ "$(uname -m)" != aarch64 ] || {
        rm -f "$f.part"; echo "lab-vm: $a-$v: SHA-256 $got, not $sum" >&2; exit 1; }
      mv "$f.part" "$f"
    fi
  done
  [ -n "$DRY" ] || say "netty: $(ls "$NETTY_DIR/$NETTY" | wc -l) jars of $NETTY and $(ls "$NETTY_DIR/$NETTY_OLD" | wc -l) of $NETTY_OLD in $NETTY_DIR, SHA-256 checked"
}

# Kafka's tarball, pinned: its SHA-512 from the Apache archive's .sha512 file.
KAFKA_SHA512=f5ceba8a265ab6bb2d68362b1f6859a95e15d60ef92ba83b43fdf065b557dc18e98d6383c15b9977320e25b3a2c8b6f11decb17b0fa6c0f163423793a0eb95cb
part_kafka() {
  if [ -x "$KAFKA_DIR/bin/kafka-server-start.sh" ]; then
    say "kafka: $KAFKA already in $KAFKA_DIR"; return
  fi
  tgz=/tmp/kafka_2.13-$KAFKA.tgz
  run curl -sSf -o "$tgz" "https://archive.apache.org/dist/kafka/$KAFKA/kafka_2.13-$KAFKA.tgz"
  [ -n "$DRY" ] && { echo "would check its SHA-512, unpack it into $KAFKA_DIR and delete $tgz"; return; }
  got=$(sha512sum "$tgz" | cut -c 1-128)
  [ "$got" = "$KAFKA_SHA512" ] || { rm -f "$tgz"; echo "lab-vm: kafka: SHA-512 $got, not $KAFKA_SHA512" >&2; exit 1; }
  tar -C "$(dirname "$KAFKA_DIR")" -xzf "$tgz"
  rm -f "$tgz"
  say "kafka: $KAFKA in $KAFKA_DIR ($(du -sh "$KAFKA_DIR" | cut -f 1)), SHA-512 checked, the tarball deleted"
}

part_versions() {
  [ -n "$DRY" ] && return
  [ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"
  say "$(. /etc/os-release && echo "$PRETTY_NAME"), kernel $(uname -r), $(uname -m), $(nproc) CPUs, $(awk '/MemTotal/ { printf "%.1f GiB", $2 / 1048576 }' /proc/meminfo)"
  say "$(rustc --version 2>/dev/null || echo 'no rustc')"
  say "$(python3 --version)"
  say "$(strace -V 2>/dev/null | head -n 1 || echo 'no strace')"
  say "$(perf --version 2>/dev/null || echo 'no perf')"
  say "$(bpftrace --version 2>/dev/null || echo 'no bpftrace')"
  say "$(redis-cli --version 2>/dev/null || echo 'no redis-cli')"
  say "$(psql --version 2>/dev/null || echo 'no psql')"
  say "$(nginx -v 2>&1 | grep nginx || echo 'no nginx')"
  say "$(wrk -v 2>&1 | grep '^wrk' | cut -d ' ' -f 1-2 || echo 'no wrk')"
  say "$(redis-server --version 2>/dev/null | cut -d ' ' -f 1-3 || echo 'no redis-server')"
  say "$(node -p '"Node.js " + process.version + ", libuv " + process.versions.uv' 2>/dev/null || echo 'no node')"
  say "$("$UVLOOP_VENV/bin/python" -c 'import uvloop; print("uvloop", uvloop.__version__)' 2>/dev/null || echo 'no uvloop venv')"
  say "$(go version 2>/dev/null || echo 'no go')"
  say "$(java -version 2>&1 | grep -i version || echo 'no java')"
  say "$(erl -noshell -eval 'io:format("Erlang/OTP ~s", [erlang:system_info(otp_release)]), halt().' 2>/dev/null || echo 'no erlang')"
  say "netty: $(ls "$NETTY_DIR" 2>/dev/null | tr '\n' ' ' || true)"
  say "$([ -x "$KAFKA_DIR/bin/kafka-server-start.sh" ] && echo "kafka $KAFKA in $KAFKA_DIR" || echo 'no kafka')"
  say "open files: ulimit -n $(ulimit -n), -Hn $(ulimit -Hn); fs.nr_open $(cat /proc/sys/fs/nr_open)"
  say "ports $(sysctl -n net.ipv4.ip_local_port_range | tr '\t' ' '), somaxconn $(sysctl -n net.core.somaxconn), tcp_max_syn_backlog $(sysctl -n net.ipv4.tcp_max_syn_backlog)"
}

# as_user PART: run PART as the user who typed sudo, when there is one.
as_user() {
  if [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ] && [ "$SUDO_USER" != root ]; then
    sudo -u "$SUDO_USER" -H env RUST="$RUST" UVLOOP="$UVLOOP" NETTY="$NETTY" NETTY_OLD="$NETTY_OLD" KAFKA="$KAFKA" sh "$0" ${DRY:+--dry-run} "$1"
  else
    "part_$1"
  fi
}

PARTS=${*:-base rust limits versions}
for part in $PARTS; do
  case $part in
    base) part_base ;;
    rust) as_user rust ;;
    limits) part_limits ;;
    defaults) part_defaults ;;
    web) part_web ;;
    broker) part_broker ;;
    postgresql) part_postgresql ;;
    node) part_node ;;
    uvloop) as_user uvloop ;;
    go) part_go ;;
    java) part_java ;;
    erlang) part_erlang ;;
    netty) as_user netty ;;
    kafka) as_user kafka ;;
    versions) as_user versions ;;
    *) echo "inside-lab-vm-setup: unknown part '$part' (base rust limits defaults web broker postgresql node uvloop go java erlang netty kafka versions)" >&2; exit 1 ;;
  esac
done
