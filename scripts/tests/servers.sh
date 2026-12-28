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
