# The wait for the servers. Each "server" does what $1 says for its address, and is ready otherwise.
servers(){ (
  set -euo pipefail
  . "$SCRIPTS/lib/common.sh"; . "$SCRIPTS/lib/servers.sh"
  ready(){ case "$1 $trouble" in "10.77.0.20 broken") return 1;; "10.77.0.21 hangs") sleep 5;; esac; }; export -f ready; export trouble=$1
  all_ready 1; echo "went on"
) }
expect passes "went on"                              "three servers that are ready" servers none
expect fails  "worker-0 started with errors"         "a server that starts with errors" servers broken
expect fails  "worker-1 did not finish starting in"  "a server that never gets ready" servers hangs

# The same wait, with an ssh that does what $1 says for worker-0.
connection(){ (
  set -euo pipefail
  . "$SCRIPTS/lib/common.sh"; . "$SCRIPTS/lib/servers.sh"
  export trouble=$1 seen=$(mktemp -u -p "$DIR") KERNEL_LIMIT=2; [ $1 != slow ] || KERNEL_LIMIT=10
  here(){   # <address> <command>. A slow server shows its old kernel to the first question.
    if [ $1 = ubuntu@10.77.0.20 ]; then
      case $trouble in
      drops) [ -e $seen ] || { touch $seen; return 255; };;
      slow) case "$2" in '[ '*) echo >> $seen; [ $(wc -l < $seen) -ge 2 ] || return 1;; esac;;
      old) case "$2" in '[ '*) return 1;; esac;;
      esac
    fi
    echo "status: done"
  }; export -f here; S=here
  if [ $trouble = drops ]; then all_ready 5; else . "$SCRIPTS/steps/kernel.sh"; fi; echo "went on"
) }
expect passes "went on"                              "a connection that drops once" connection drops
expect passes "went on"                              "a server that is slow to restart" connection slow
expect fails  "worker-0 doesn't run its newest"      "a server that stays on its old kernel" connection old
