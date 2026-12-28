#!/bin/bash
# Builds the test cluster from nothing, then proves that it works with one power cut. Stops at the first part that fails.
set -euo pipefail
SCRIPTS=$(cd "$(dirname "$0")" && pwd); . "$SCRIPTS/lib/common.sh"
. "$SCRIPTS/lib/host.sh"
check_host

mkdir -p $W; LOG=$W/build-$(date +%m%d-%H%M%S).log
. "$SCRIPTS/lib/stop.sh"
for part in 1-servers.sh 2-virtax.sh 3-gate1.sh; do
  step "=== $part"
  setsid "$SCRIPTS/$part" < /dev/null & pid=$!      # a session of its own, so that a stop finds all that it started
  wait $pid
done
step "BUILT: virtax $VER runs in $W, and it survived a power cut. The log is $LOG"
