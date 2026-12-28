#!/bin/bash
# Gate 1: protect one machine by hand, kill its server, restore it on the other one. Fails if any of three checks does.
set -euo pipefail
SCRIPTS=$(cd "$(dirname "$0")" && pwd); . "$SCRIPTS/lib/common.sh"
. "$SCRIPTS/lib/vx.sh"
T=$(date +%H%M%S); OUT=$HOME/cluster/results/$T; mkdir -p $OUT

. "$SCRIPTS/gate1/say.sh"
. "$SCRIPTS/gate1/end.sh"
. "$SCRIPTS/gate1/answers.sh"
. "$SCRIPTS/gate1/workers.sh"
. "$SCRIPTS/gate1/network.sh"
. "$SCRIPTS/gate1/quiet.sh"
. "$SCRIPTS/gate1/machine.sh"
. "$SCRIPTS/gate1/probe.sh"
. "$SCRIPTS/gate1/snapshots.sh"
. "$SCRIPTS/gate1/power-cut.sh"
. "$SCRIPTS/gate1/restore.sh"
. "$SCRIPTS/gate1/check-answer.sh"
. "$SCRIPTS/gate1/check-memory.sh"
. "$SCRIPTS/gate1/return.sh"
. "$SCRIPTS/gate1/check-copies.sh"
. "$SCRIPTS/gate1/check-servers.sh"
. "$SCRIPTS/gate1/verdict.sh"
