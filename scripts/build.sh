#!/bin/bash
# Builds the test cluster from nothing, then proves that it works with one power cut. Stops at the first part that fails.
set -euo pipefail
SCRIPTS=$(cd "$(dirname "$0")" && pwd); . "$SCRIPTS/lib/common.sh"
. "$SCRIPTS/lib/host.sh"
check_host

mkdir -p $W; LOG=$W/build-$(date +%m%d-%H%M%S).log
for part in 1-servers.sh 2-virtax.sh 3-gate1.sh; do
  step "=== $part" | tee -a $LOG
  "$SCRIPTS/$part" 2>&1 < /dev/null | tee -a $LOG || { step "STOPPED in $part. The lines above say why. They are also in $LOG" | tee -a $LOG; exit 1; }
done
step "BUILT: virtax $VER runs in $W, and it survived a power cut. The log is $LOG" | tee -a $LOG
