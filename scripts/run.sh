#!/bin/bash
# Removes the machines that earlier tests made, and only those. Then runs one test, which prints into ~/cluster/3.log.
set -euo pipefail
SCRIPTS=$(cd "$(dirname "$0")" && pwd); . "$SCRIPTS/lib/common.sh"
. "$SCRIPTS/lib/vx.sh"
for m in $(vx machine list --json | jq -r '.machines[]|select(.name|startswith("shop-")).id'); do
  vx machine stop $m --force >/dev/null 2>&1 || true
  for i in 1 2 3 4 5 6; do vx machine remove $m --disks all >/dev/null 2>&1 && break; sleep 0.5; done
done
exec "$SCRIPTS/3-gate1.sh" > $W/3.log 2>&1 < /dev/null
