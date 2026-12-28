#!/bin/bash
# Starts the servers, sets up shared storage on ctl-0 and installs virtax.
set -euo pipefail
SCRIPTS=$(cd "$(dirname "$0")" && pwd); . "$SCRIPTS/lib/common.sh"
cd $W

. "$SCRIPTS/lib/servers.sh"
. "$SCRIPTS/steps/start.sh"
. "$SCRIPTS/steps/kernel.sh"
. "$SCRIPTS/steps/storage.sh"
. "$SCRIPTS/steps/ssh-config.sh"
mkdir -p virtax && cd virtax
. "$SCRIPTS/steps/cluster-file.sh"
. "$SCRIPTS/steps/install.sh"
step "done"
