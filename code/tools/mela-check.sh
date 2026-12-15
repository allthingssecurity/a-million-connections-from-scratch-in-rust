#!/bin/sh
# Builds mela the way every chapter must leave it: formatted, no warnings,
# clippy clean, tests passing, no dependency but `libc`, and unsafe code
# only in the modules that call the kernel. Niced, 2 jobs, one shared build
# folder (scale-book/target), so the Mac stays responsive and the disk
# holds one build, not one per chapter.
#   sh code/tools/mela-check.sh
# The referees in code/referees/ (Tokio, mio, and the other runtimes'
# servers) are not part of the workspace and are not checked here.
set -e
CODE=$(cd "$(dirname "$0")/.." && pwd)
[ -f "$CODE/lab/env.sh" ] && . "$CODE/lab/env.sh"
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$CODE/../target}
cd "$CODE"
nice -n 19 cargo fmt --check
RUSTFLAGS="-D warnings" nice -n 19 cargo build -q -j 2 --all-targets
nice -n 19 cargo clippy -q -j 2 --all-targets -- -D warnings
nice -n 19 cargo test -q -j 2
# From scratch (WRITERS.md): mela's only dependency is libc, from the first
# chapter that calls the kernel directly. No mio, no Tokio, no other crate.
DEPS=$(nice -n 19 cargo tree -q -p mela -e normal --prefix none |
  sed 's/ .*//' | sort -u |
  grep -v -x -e mela -e libc || true)
if [ -n "$DEPS" ]; then
  echo "mela-check: mela depends on crates the book does not allow: $DEPS" >&2
  exit 1
fi
# Unsafe code (WRITERS.md, mela: the design): lib.rs denies it, and only the
# modules that call the kernel through libc may allow it: src/sys/ (and,
# for the chapter's own programs, a src/bin/ file that says why). Every
# unsafe block carries a `// SAFETY:` comment.
if [ -f mela/src/lib.rs ] && grep -q '^pub mod\|^mod ' mela/src/lib.rs; then
  grep -q '^#!\[deny(unsafe_code)\]' mela/src/lib.rs || {
    echo "mela-check: mela/src/lib.rs has modules but no #![deny(unsafe_code)]" >&2
    exit 1
  }
fi
BAD=$(grep -rlE '^[[:space:]]*#!?\[allow\([^]]*unsafe_code' mela/src 2>/dev/null |
  grep -v -e '^mela/src/sys/' -e '^mela/src/bin/' || true)
if [ -n "$BAD" ]; then
  echo "mela-check: allow(unsafe_code) outside mela/src/sys/ and src/bin/: $BAD" >&2
  exit 1
fi
for f in $(grep -rlE 'unsafe[[:space:]]*\{' mela/src 2>/dev/null || true); do
  blocks=$(grep -cE 'unsafe[[:space:]]*\{' "$f")
  notes=$(grep -c '// SAFETY:' "$f" || true)
  if [ "$notes" -lt "$blocks" ]; then
    echo "mela-check: $f has $blocks unsafe blocks and $notes // SAFETY: comments" >&2
    exit 1
  fi
done
echo "mela: builds clean, no dependency the book does not allow ($(rustc --version))"
