#!/bin/sh
# Chapter 16: the limits a million connections on one Linux machine meet,
# raised one at a time, and put back. Runs INSIDE the lab VM, or on your own
# Linux machine (Choice B), as the administrator; never on the Mac:
#
#   sudo sh code/lab/million-limits.sh show
#   sudo sh code/lab/million-limits.sh ubuntu
#       Ubuntu's own values, now, to meet each limit in turn as chapter 16
#       does (the lab VM has had the raised ones since chapter 4)
#   sudo sh code/lab/million-limits.sh apply [files] [ports] [queue]
#       raise these (no name: all three), now and after a restart:
#         files  2,100,000 open files for every new login
#                (/etc/security/limits.d/91-mela-million.conf), and
#                fs.nr_open if it is lower; for the shell you are in, type
#                  sudo prlimit --nofile=2100000:2100000 --pid $$
#         ports  net.ipv4.ip_local_port_range = 1024 65535
#         queue  net.core.somaxconn = 65535, net.ipv4.tcp_max_syn_backlog = 65535
#       (the sysctl values in /etc/sysctl.d/91-mela-million.conf)
#   sudo sh code/lab/million-limits.sh undo
#       the values from before the first `ubuntu` or `apply`, and both files
#       above deleted
#
# The values from before are kept in /var/lib/mela-lab/million-limits.before
# (written once, by the first `ubuntu` or `apply`; `undo` deletes it). It
# changes nothing else: tcp_mem and the socket buffers stay as they are
# (chapter 16 measures them and leaves them), and so does conntrack.
# --dry-run (first argument) prints what it would do.
set -e
DRY=
[ "${1:-}" = "--dry-run" ] && { DRY=1; shift; }
CMD=${1:-show}
[ $# -gt 0 ] && shift
NOFILE=${BOX_NOFILE:-2100000}
WIDE_PORTS=${BOX_PORT_RANGE:-1024 65535}
QUEUE=${BOX_SOMAXCONN:-65535}
SAVED=/var/lib/mela-lab/million-limits.before
SYSCTL_FILE=/etc/sysctl.d/91-mela-million.conf
LIMITS_FILE=/etc/security/limits.d/91-mela-million.conf
KEYS="net.ipv4.ip_local_port_range net.core.somaxconn net.ipv4.tcp_max_syn_backlog fs.nr_open"
say() { echo "million-limits: $*"; }
run() { if [ -n "$DRY" ]; then echo "would run: $*"; else "$@"; fi; }

[ "$(uname -s)" = Linux ] || { say "Linux only (the lab VM, or your own Linux machine)"; exit 1; }
if [ "$CMD" != show ] && [ -z "$DRY" ] && [ "$(id -u)" != 0 ]; then
  say "run it with sudo: sudo sh $0 $CMD $*"
  exit 1
fi

show() {
  say "open files in this shell: soft $(ulimit -Sn), hard $(ulimit -Hn); fs.nr_open $(sysctl -n fs.nr_open)"
  say "ports $(sysctl -n net.ipv4.ip_local_port_range | tr '\t' ' '), somaxconn $(sysctl -n net.core.somaxconn), tcp_max_syn_backlog $(sysctl -n net.ipv4.tcp_max_syn_backlog)"
  say "tcp_mem $(sysctl -n net.ipv4.tcp_mem | tr '\t' ' ') pages"
}
# Keeps today's values once, before the first change.
save() {
  [ -e "$SAVED" ] && return 0
  if [ -n "$DRY" ]; then echo "would save $KEYS into $SAVED"; return 0; fi
  mkdir -p "$(dirname "$SAVED")"
  for k in $KEYS; do echo "$k = $(sysctl -n "$k" | tr '\t' ' ')"; done >"$SAVED"
  say "saved today's values in $SAVED"
}
# set KEY VALUE: now, and into the file for restarts.
set_now() {
  run sysctl -q -w "$1=$2"
  [ -n "$DRY" ] && return 0
  touch "$SYSCTL_FILE"
  grep -v "^$1 " "$SYSCTL_FILE" >"$SYSCTL_FILE.new" || true
  echo "$1 = $2" >>"$SYSCTL_FILE.new"
  mv "$SYSCTL_FILE.new" "$SYSCTL_FILE"
}

case $CMD in
  show) show ;;
  ubuntu)
    save
    # Ubuntu 26.04's own values (research/lab-probe.md §2.2). Open files:
    # a new login gets 1024 and 524288 again once the files that raised
    # it are gone; this script does not touch chapter 0's.
    run sysctl -q -w net.ipv4.ip_local_port_range="32768 60999" net.core.somaxconn=4096 \
      net.ipv4.tcp_max_syn_backlog=1024
    show
    ;;
  apply)
    save
    parts=${*:-files ports queue}
    for p in $parts; do
      case $p in
        files)
          if [ "$(sysctl -n fs.nr_open)" -lt "$NOFILE" ]; then set_now fs.nr_open "$NOFILE"; fi
          if [ -n "$DRY" ]; then
            echo "would write $LIMITS_FILE: * soft nofile $NOFILE, * hard nofile $NOFILE"
          else
            printf '%s\n' "# chapter 16 (code/lab/million-limits.sh): open files for every login" \
              "* soft nofile $NOFILE" "* hard nofile $NOFILE" >"$LIMITS_FILE"
          fi
          say "files: $NOFILE for every new login; for this shell: sudo prlimit --nofile=$NOFILE:$NOFILE --pid \$\$"
          ;;
        ports) set_now net.ipv4.ip_local_port_range "$WIDE_PORTS" ;;
        queue)
          set_now net.core.somaxconn "$QUEUE"
          set_now net.ipv4.tcp_max_syn_backlog "$QUEUE"
          ;;
        *) say "unknown part '$p' (files ports queue)"; exit 1 ;;
      esac
    done
    show
    ;;
  undo)
    if [ ! -e "$SAVED" ]; then
      say "nothing to undo: no $SAVED"
    else
      while IFS='=' read -r k v; do
        k=$(echo "$k" | tr -d ' ')
        v=$(echo "$v" | sed 's/^ *//')
        [ -n "$k" ] && run sysctl -q -w "$k=$v"
      done <"$SAVED"
      run rm -f "$SAVED"
    fi
    run rm -f "$SYSCTL_FILE" "$LIMITS_FILE"
    show
    ;;
  *) say "usage: sudo sh $0 [--dry-run] show|ubuntu|apply [files] [ports] [queue]|undo"; exit 1 ;;
esac
