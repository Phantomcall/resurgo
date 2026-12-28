# The end of the test, with a power cut at 100 that was confirmed at 101. Takes the probe's lines, the machines that virtax
# lists, and how many machines worker-0 and worker-1 themselves run: "0 1" if left out, "?" for a worker that can't be asked,
# and "none" for one whose kernel has no such list. The command for the worker really runs, with a stand-in for that list.
# $4 is what virtax lists from the second question on, if that is something else.
gate1(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"
  OUT=$(mktemp -d -p "$DIR"); T=1; C=100; OFF=101; printf '%s\n' "$1" > $OUT/probe; machines="{\"machines\":[$2]}"; run=${3:-0 1}
  later=${4-}; AGREE_LIMIT=0; [ -z "$later" ] || AGREE_LIMIT=5
  vx(){ echo "$machines"; [ -z "$later" ] || machines="{\"machines\":[$later]}"; }; sleep(){ :; }
  here(){ local n; case $1 in *.20) n=${run% *};; *) n=${run#* };; esac; [ "$n" != "?" ] || return 255; n=$n bash -c "$2"; }; S=here
  sudo(){ [ $n != none ] || return 2; printf '%s\n' exits halt_exits nx-lpage-13; seq -f '61%g-13' $n; }; export -f sudo
  for piece in say end answers check-answer check-memory check-servers check-copies verdict; do . "$SCRIPTS/gate1/$piece.sh"; done
) | last_line; }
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
expect fails  "worker-0 itself runs 1 machines, but virtax says 0"  "a second copy that virtax doesn't know of" gate1 "$before"$'\n'"$after" "$new" "1 1"
expect fails  "worker-1 itself runs 0 machines, but virtax says 1"  "a copy that only virtax's list shows" gate1 "$before"$'\n'"$after" "$new" "0 0"
expect fails  "an unknown number of"  "a worker that can't be asked" gate1 "$before"$'\n'"$after" "$new" "? 1"
expect fails  "an unknown number of"  "a worker whose kernel has no list" gate1 "$before"$'\n'"$after" "$new" "none 1"
starting='{"id":"mch_9","name":"other","phase":"stopped","on":"worker-0"}'
expect passes "Asking again"         "another machine that is just starting" gate1 "$before"$'\n'"$after" "$new,$starting" "1 1" "$new,${starting/stopped/running}"
expect fails  "exactly one"          "a second copy that virtax lists a moment later" gate1 "$before"$'\n'"$after" "$new" "1 1" "$new,${new/worker-1/worker-0}"
