#!/bin/sh
# Sets up the book's lab, in parts. Nothing here uses sudo on the Mac, and
# nothing here reads or writes ~/.ssh.
#
#   mac       checks the machine's tools: git, python3 (3.9 or newer), Rust
#             through rustup, curl, the referees' clients redis-cli and psql
#             (Homebrew's, or the ones `clients` builds), and (from chapter
#             4) limactl. It installs nothing; it says what would.
#   clients   builds redis-cli and psql from their source archives into
#             code/lab/clients/ (not in git), for a Mac with no Homebrew and
#             no admin rights: each archive's sha256 is checked against
#             env.sh before it is unpacked. Needs only the build tools.
#             About 48 MB of downloads, deleted after the build; about a
#             minute of building, niced, 2 jobs.
#   vm        chapter 4 on: creates the lab VM mela-lab (linux-box.sh
#             create): Ubuntu 26.04, 8 CPUs, 16 GiB, 20 GiB of disk, the
#             tools, Rust, and the limits a million connections need
#
#   sh code/lab/setup.sh                     # mac
#   sh code/lab/setup.sh clients mac         # build the clients, then check
#   sh code/lab/setup.sh --dry-run vm        # print what it would do
#
# Safe to repeat. Every version, URL and hash comes from env.sh. Works in a
# git checkout, a writer's worktree and a ZIP download, under bash, zsh or
# dash. The VM is made once (chapter 4) and kept, stopped when idle; it is
# never any Lima instance but mela-lab (linux-box.sh refuses the rest).
set -e
LAB=$(cd "$(dirname "$0")" && pwd)
. "$LAB/env.sh"
DRY=
[ "${1:-}" = "--dry-run" ] && { DRY=--dry-run; shift; }

say() { echo "setup: $*"; }
die() { echo "setup: error: $*" >&2; exit 1; }

# version_ge HAVE WANT: true when dotted version HAVE >= WANT.
version_ge() {
  awk -v h="$1" -v w="$2" 'BEGIN {
    n = split(h, a, "."); m = split(w, b, ".");
    for (i = 1; i <= (n > m ? n : m); i++) {
      x = a[i] + 0; y = b[i] + 0;
      if (x > y) exit 0; if (x < y) exit 1;
    }
    exit 0 }'
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 "$1" | cut -d ' ' -f 1
  fi
}

# fetch URL FILE SHA256: download unless FILE is there with the right hash;
# a file that does not match is never kept.
fetch() {
  if [ -f "$2" ] && [ "$(sha256_of "$2")" = "$3" ]; then
    say "ok      ${2#"$BOOK"/} (sha256 checked)"
    return
  fi
  if [ -n "$DRY" ]; then echo "would fetch: $1"; return; fi
  command -v curl >/dev/null 2>&1 || die "no curl"
  mkdir -p "$(dirname "$2")"
  say "fetch   $1"
  nice -n 10 curl -fsSL --retry 3 --retry-delay 2 -o "$2.part" "$1" || {
    rm -f "$2.part"
    die "download failed: $1"
  }
  got=$(sha256_of "$2.part")
  if [ "$got" != "$3" ]; then
    rm -f "$2.part"
    die "$1: sha256 is $got, expected $3"
  fi
  mv "$2.part" "$2"
  say "ok      ${2#"$BOOK"/} (sha256 checked)"
}

# The referees' clients without Homebrew: redis-cli from Redis's archive
# (`make redis-cli`, no TLS), psql from PostgreSQL's (configure without ICU
# and readline, then only libpq and psql). Both land in code/lab/clients/
# (bin/redis-cli, pg/bin/psql); psql finds its libpq there by its full path,
# so the folder stays where it was built.
setup_clients() {
  dest=$CLIENTS
  # redis-cli prints "redis-cli 8.12.2 (git:3b3ab2e3)" when built from the archive
  if [ -x "$dest/bin/redis-cli" ] && "$dest/bin/redis-cli" --version 2>/dev/null | grep -q "^redis-cli $REDIS_VERSION\( \|\$\)"; then
    say "ok      redis-cli $REDIS_VERSION in code/lab/clients/bin"
  else
    fetch "$REDIS_URL" "$CACHE/redis-$REDIS_VERSION.tar.gz" "$REDIS_SHA256"
    if [ -n "$DRY" ]; then
      echo "would build: redis-$REDIS_VERSION: make redis-cli -> $dest/bin/redis-cli"
    else
      rm -rf "$CACHE/redis-$REDIS_VERSION"
      tar -xzf "$CACHE/redis-$REDIS_VERSION.tar.gz" -C "$CACHE"
      say "build   redis-cli $REDIS_VERSION (log: code/lab/cache/redis-build.log)"
      # GIT_CEILING_DIRECTORIES: Redis's build stamps the version with the
      # commit of any git checkout around it, which here would be the book's.
      (cd "$CACHE/redis-$REDIS_VERSION" && GIT_CEILING_DIRECTORIES="$CACHE" \
        nice -n 19 make -j 2 redis-cli BUILD_TLS=no) \
        >"$CACHE/redis-build.log" 2>&1 || die "redis-cli did not build: see code/lab/cache/redis-build.log"
      mkdir -p "$dest/bin"
      cp "$CACHE/redis-$REDIS_VERSION/src/redis-cli" "$dest/bin/redis-cli"
      rm -rf "$CACHE/redis-$REDIS_VERSION" "$CACHE/redis-$REDIS_VERSION.tar.gz"
      say "ok      $("$dest/bin/redis-cli" --version) in code/lab/clients/bin"
    fi
  fi
  if [ -x "$dest/pg/bin/psql" ] && "$dest/pg/bin/psql" --version 2>/dev/null | grep -q " $PG_VERSION\$"; then
    say "ok      psql $PG_VERSION in code/lab/clients/pg/bin"
  else
    fetch "$PG_URL" "$CACHE/postgresql-$PG_VERSION.tar.bz2" "$PG_SHA256"
    if [ -n "$DRY" ]; then
      echo "would build: postgresql-$PG_VERSION: configure, then libpq and psql only -> $dest/pg/bin/psql"
    else
      rm -rf "$CACHE/postgresql-$PG_VERSION"
      tar -xjf "$CACHE/postgresql-$PG_VERSION.tar.bz2" -C "$CACHE"
      say "build   psql $PG_VERSION (log: code/lab/cache/psql-build.log)"
      (cd "$CACHE/postgresql-$PG_VERSION" &&
        nice -n 19 ./configure --prefix="$dest/pg" --without-icu --without-readline &&
        nice -n 19 make -s -j 2 -C src/backend generated-headers &&
        nice -n 19 make -s -j 2 -C src/bin/psql &&
        nice -n 19 make -s -C src/bin/psql install &&
        nice -n 19 make -s -C src/interfaces/libpq install) \
        >"$CACHE/psql-build.log" 2>&1 || die "psql did not build: see code/lab/cache/psql-build.log"
      rm -rf "$CACHE/postgresql-$PG_VERSION" "$CACHE/postgresql-$PG_VERSION.tar.bz2"
      say "ok      $("$dest/pg/bin/psql" --version) in code/lab/clients/pg/bin"
    fi
  fi
}

# find_tool NAME: the one `clients` built (the versions env.sh pins), or
# else the tool on PATH.
find_tool() {
  for p in "$CLIENTS/bin/$1" "$CLIENTS/pg/bin/$1"; do
    [ -x "$p" ] && { echo "$p"; return; }
  done
  command -v "$1" 2>/dev/null
}

setup_mac() {
  missing=
  command -v git >/dev/null 2>&1 && say "ok      $(git --version)" ||
    { say "missing git"; missing="$missing git"; }
  if command -v python3 >/dev/null 2>&1; then
    pv=$(python3 -c 'import sys; print("%d.%d" % sys.version_info[:2])')
    version_ge "$pv" "$PYTHON_MIN" && say "ok      python3 $pv" ||
      { say "python3 $pv is older than $PYTHON_MIN"; missing="$missing python3"; }
  else
    say "missing python3"; missing="$missing python3"
  fi
  if command -v rustup >/dev/null 2>&1; then
    # rust-toolchain.toml in code/ names the version; rustup fetches it on
    # the first cargo command there.
    say "ok      rustup ($(rustup --version 2>/dev/null | head -n 1)); code/ pins Rust $RUST"
  else
    say "missing rustup: https://rustup.rs (the book's Before you start)"; missing="$missing rustup"
  fi
  command -v curl >/dev/null 2>&1 && say "ok      $(curl --version | head -n 1 | cut -d ' ' -f 1-2)" ||
    { say "missing curl"; missing="$missing curl"; }
  # The referees' clients: needed from chapter 9 (curl), 10 (redis-cli)
  # and 11 (psql); missing ones are reported, not fatal.
  if r=$(find_tool redis-cli); then say "ok      $("$r" --version) (${r#"$BOOK"/})"; else
    say "no redis-cli yet (chapter 10: brew install redis, or sh code/lab/setup.sh clients)"; fi
  if p=$(find_tool psql); then say "ok      $("$p" --version) (${p#"$BOOK"/})"; else
    say "no psql yet (chapter 11: brew install libpq, or sh code/lab/setup.sh clients)"; fi
  if command -v limactl >/dev/null 2>&1; then
    lv=$(limactl --version | awk '{ print $NF }')
    version_ge "$lv" "$LIMA_VERSION" && say "ok      limactl $lv (the lab VM, from chapter 4)" ||
      say "limactl $lv is older than $LIMA_VERSION (needed from chapter 4: brew upgrade lima, or Lima $LIMA_VERSION's release archive, as in Before you start)"
  else
    case $(uname -s) in
      Darwin) say "no limactl on PATH yet (needed from chapter 4: brew install lima, or without Homebrew Lima $LIMA_VERSION's release archive in ~/.local, as in Before you start)" ;;
      *) say "no limactl (on Linux the lab VM is optional: your own machine is the Linux side)" ;;
    esac
  fi
  if [ "$(uname -s)" = Darwin ]; then
    say "open files: ulimit -n is $(ulimit -n) in this shell, kern.maxfilesperproc $(sysctl -n kern.maxfilesperproc)"
  fi
  if [ -n "$missing" ]; then
    case $(uname -s) in
      Darwin) die "missing:$missing (rustup from https://rustup.rs; git, python3 and curl come with the Xcode command line tools and macOS)" ;;
      *) die "install:$missing (apt: git python3 curl build-essential; rustup from https://rustup.rs)" ;;
    esac
  fi
}

ALL="mac"
PARTS=${*:-$ALL}
for part in $PARTS; do
  case $part in
    mac) setup_mac ;;
    clients) setup_clients ;;
    vm) sh "$LAB/linux-box.sh" $DRY create ;;
    *) die "unknown part '$part' (mac clients vm)" ;;
  esac
done
say "done: $PARTS"
