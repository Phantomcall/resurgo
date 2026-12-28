#!/bin/bash
# Tries the checks of 3-gate1.sh, and the wait for the servers, on made-up results. Needs no cluster and changes nothing.
set -uo pipefail
SCRIPTS=$(cd "$(dirname "$0")/.." && pwd); DIR=$(mktemp -d); trap 'rm -r "$DIR"' EXIT; bad=0

# expect <passes|fails> <words it has to say> <what is tried> <command>
expect(){
  local want=$1 words=$2 what=$3 got=passes out; shift 3
  out=$("$@" 2>&1) || got=fails
  if [ $got = $want ] && [[ $out == *"$words"* ]]; then echo "ok    $what"
  else echo "WRONG $what: it $got, and said:"; echo "$out" | sed 's/^/      /'; bad=1; fi
}

# The end of the test, with a power cut at 100 that was confirmed at 101. Takes the probe's lines and the machines.
gate1(){ (
  set -euo pipefail
  OUT=$(mktemp -d -p "$DIR"); T=1; C=100; OFF=101; printf '%s\n' "$1" > $OUT/probe; machines="{\"machines\":[$2]}"
  vx(){ echo "$machines"; }; sleep(){ :; }
  for piece in say answers check-answer check-memory check-copies verdict; do . "$SCRIPTS/gate1/$piece.sh"; done
) }
before='99.5 {"counter": 68, "boot": "aa"}'; after='112.3 {"counter": 56, "boot": "aa"}'
new='{"id":"mch_2","name":"shop-1","phase":"running","on":"worker-1"}'; other='{"id":"mch_9","name":"shop-0","phase":"stopped"}'

expect passes "GATE 1 PASSED"        "a good recovery" gate1 "$before"$'\n'"102 none"$'\n'"$after" "$new"
expect passes "after 12.3s"          "it says how long it took, and ignores other machines" gate1 "$before"$'\n'"$after" "$new,$other"
expect fails  "never answered again" "a machine that never comes back" gate1 "$before"$'\n'"102 none" "$new"
expect fails  "never answered again" "only the old copy answers, before its power is off" gate1 "$before"$'\n'"100.9 ${before#* }"$'\n'"102 none" "$new"
expect fails  "the memory is gone"   "a machine that started afresh" gate1 "$before"$'\n''112.3 {"counter": 3, "boot": "bb"}' "$new"
expect fails  "the memory is gone"   "no answer before the cut to compare with" gate1 "98 none"$'\n'"$after" "$new"
expect fails  "the memory is gone"   "answers that don't say which start they come from" gate1 '99.5 {"counter": 68}'$'\n''112.3 {"counter": 56}' "$new"
expect fails  "exactly one"          "two copies" gate1 "$before"$'\n'"$after" "$new,${new/worker-1/worker-0}"
expect fails  "exactly one"          "no copy" gate1 "$before"$'\n'"$after" "$other"
expect fails  "exactly one"          "one copy, on the wrong server" gate1 "$before"$'\n'"$after" "${new/worker-1/worker-0}"
expect fails  "exactly one"          "one copy, but it is stopped" gate1 "$before"$'\n'"$after" "${new/running/stopped}"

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

[ $bad = 0 ] && echo "All good." || { echo "Some checks are wrong."; exit 1; }
