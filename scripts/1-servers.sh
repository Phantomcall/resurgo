#!/bin/bash
# Builds three virtual servers on this host: ctl-0, worker-0, worker-1.
set -euo pipefail
SCRIPTS=$(cd "$(dirname "$0")" && pwd); . "$SCRIPTS/lib/common.sh"
mkdir -p $W && cd $W

. "$SCRIPTS/steps/packages.sh"
. "$SCRIPTS/steps/image.sh"
. "$SCRIPTS/steps/ssh-key.sh"
. "$SCRIPTS/steps/network.sh"
. "$SCRIPTS/steps/disks.sh"
step "done"
