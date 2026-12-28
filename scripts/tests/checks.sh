#!/bin/bash
# Tries the scripts' checks on made-up results. Needs no cluster and changes nothing.
set -uo pipefail
SCRIPTS=$(cd "$(dirname "$0")/.." && pwd); DIR=$(mktemp -d); trap 'rm -r "$DIR"' EXIT; bad=0
. "$SCRIPTS/tests/expect.sh"
for t in gate1 servers host steps build; do echo "--- $t"; . "$SCRIPTS/tests/$t.sh"; done
[ $bad = 0 ] && echo "All good." || { echo "Some checks are wrong."; exit 1; }
