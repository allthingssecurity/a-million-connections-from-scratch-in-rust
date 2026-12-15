#!/bin/sh
# The lab VM, mela-lab: one Lima VM on the Mac (Ubuntu 26.04, 8 CPUs,
# 16 GiB, 20 GiB disk), from chapter 4 on. It gives the book what the Mac
# cannot (research/lab-probe.md §0, §1, §2):
#   - epoll, which exists only on Linux (chapter 4 on);
#   - room for a million connections: on Linux all of 127/8 is local, so a
#     client can connect from 64 source addresses, and the limits can be
#     raised with sudo inside the VM (the Mac needs neither);
#   - strace, perf (software events only: no hardware counters in the VM)
#     and bpftrace, to see which system calls each runtime makes;
#   - a Linux machine for the end-of-book verification (VERIFY.md).
#
#   create   make the VM, start it, and run the inside script: the tools,
#            Rust, the limits; print versions
#   setup    run the inside script again (safe to repeat); `setup PART...`
#            runs only those parts (base rust limits defaults versions)
#   run DIR CMD...
#            copy DIR (a checkout or a chapter's worktree) to the VM's own
#            disk and run CMD there, e.g.
#            linux-box.sh run ../scale-book-ch16 sh code/ch16-a-million/run.sh
#   shell    log in;  start | stop | delete | status
#   --dry-run (first argument) prints the commands instead of running them.
#
# The network: no guest port is forwarded to the Mac. Every forward rule is
# "ignore", TCP and UDP, for both guest addresses (lab-probe §2.1: otherwise
# Lima's guest agent watches every listening socket for ports to forward,
# and a million-connection run has a lot of them). Everything the book
# measures in the VM runs inside it, client and server.
#
# It acts on the VM named mela-lab and on no other: it refuses any other
# BOX, and the Lima instance `vmm` (BOX_NEVER in env.sh) by name. limactl
# runs niced, so the Mac stays responsive. Stop the VM when you are done.
# Usage: linux-box.sh [--dry-run] create|setup [PART...]|run DIR CMD...|shell|start|stop|delete|status
LAB=$(cd "$(dirname "$0")" && pwd)
. "$LAB/env.sh"
DRY=
[ "${1:-}" = "--dry-run" ] && { DRY=1; shift; }
CMD=${1:-}
[ -n "$CMD" ] && shift
usage() { sed -n 's/^# Usage: //p' "$0"; exit 1; }
for never in $BOX_NEVER; do
  [ "$BOX" = "$never" ] && { echo "linux-box: refusing to touch the Lima instance '$BOX'" >&2; exit 1; }
done
[ "$BOX" = "mela-lab" ] || {
  echo "linux-box: refusing the Lima instance '$BOX': this script acts on mela-lab only" >&2
  exit 1
}
run() {
  if [ -n "$DRY" ]; then echo "would run: $*"; else "$@"; fi
}
L() { run nice -n 10 "$LIMACTL" "$@"; }
# in_box PARTS: the inside script, from the read-only mount of code/lab/.
# The VM mounts the lab folder of the copy of the code that created it; from
# another copy that path is not there, so say so instead of failing later.
in_box() {
  mounted=$("$LIMACTL" list "$BOX" --format '{{range .Config.Mounts}}{{.Location}}
{{end}}' 2>/dev/null)
  if [ -n "$mounted" ] && ! printf '%s\n' "$mounted" | grep -qxF "$LAB"; then
    echo "linux-box: $BOX was made from another copy of the code: it mounts" >&2
    printf '%s\n' "$mounted" | sed 's/^/  /' >&2
    echo "linux-box: the VM is set up already and works from this copy as it is: the code goes in with" >&2
    echo "  sh code/lab/linux-box.sh run . 'cd code && cargo build -q --release'" >&2
    echo "linux-box: to run its setup again, run this from that copy, or delete the VM" >&2
    echo "  (sh code/lab/linux-box.sh delete) and create it again from this one" >&2
    [ "$CMD" = create ] && exit 0
    exit 1
  fi
  L shell --workdir / "$BOX" env RUST="$RUST" BOX_NOFILE="$BOX_NOFILE" \
    BOX_PORT_RANGE="$BOX_PORT_RANGE" BOX_SOMAXCONN="$BOX_SOMAXCONN" \
    sh "$LAB/inside-lab-vm-setup.sh" "$@"
}
exists() { "$LIMACTL" list -q 2>/dev/null | grep -qx "$BOX"; }
FORWARDS='.portForwards = [{"guestIP": "0.0.0.0", "guestPortRange": [1, 65535], "proto": "any", "ignore": true}, {"guestIP": "127.0.0.1", "guestPortRange": [1, 65535], "proto": "any", "ignore": true}]'
case $CMD in
  create)
    if exists; then
      echo "$BOX exists already: linux-box.sh start, or setup to reinstall"
    else
      # Only the lab folder is mounted (read-only, for the setup script);
      # chapter code is copied in with `run`, so the VM builds on its own
      # disk. No containerd: the book never uses it.
      L create --name="$BOX" --cpus="$BOX_CPUS" --memory="$BOX_MEMORY" \
        --disk="$BOX_DISK" --mount-only "$LAB" --containerd=none \
        --set "$FORWARDS" --tty=false "$BOX_TEMPLATE" || exit 1
    fi
    L start "$BOX" || exit 1
    in_box base rust limits versions
    ;;
  setup)
    exists || [ -n "$DRY" ] || { echo "linux-box: no VM $BOX yet: linux-box.sh create" >&2; exit 1; }
    if [ $# -eq 0 ]; then in_box base rust limits versions; else in_box "$@"; fi ;;
  run)
    DIR=${1:-}
    [ -n "$DIR" ] && [ -d "$DIR" ] && [ $# -ge 2 ] || usage
    shift
    # An absolute path first: `run .` would otherwise name the copy "."
    # and spill the checkout straight into ~/work.
    DIR=$(cd "$DIR" && pwd)
    NAME=$(basename "$DIR")
    L shell --workdir / "$BOX" sh -c "rm -rf \"\$HOME/work/$NAME\" && mkdir -p \"\$HOME/work\"" || exit 1
    L copy -r "$DIR" "$BOX:work/$NAME" || exit 1
    L shell --workdir / "$BOX" sh -c "cd \"\$HOME/work/$NAME\" && . \"\$HOME/.cargo/env\" && $*"
    ;;
  shell) L shell "$BOX" ;;
  start) L start "$BOX" ;;
  stop) L stop "$BOX" ;;
  delete) L delete -f "$BOX" ;;
  status) L list ;;
  *) usage ;;
esac
