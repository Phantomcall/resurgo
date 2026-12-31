#!/bin/bash
# Tries the scripts' checks on made-up results. Needs no cluster and changes nothing.
set -uo pipefail
SCRIPTS=$(cd "$(dirname "$0")/.." && pwd); DIR=$(mktemp -d); trap 'rm -r "$DIR"' EXIT; bad=0
. "$SCRIPTS/tests/expect.sh"
pid=(); tests=(gate1 pieces servers host power link pause steps packages build stop)
for t in ${tests[@]}; do ( . "$SCRIPTS/tests/$t.sh"; exit $bad ) > "$DIR/$t.out" 2>&1 & pid[${#pid[@]}]=$!; done      # all at once
for i in ${!tests[@]}; do wait ${pid[i]} || bad=1; echo "--- ${tests[i]}"; cat "$DIR/${tests[i]}.out"; done
[ $bad = 0 ] && echo "All good." || { echo "Some checks are wrong."; exit 1; }
