# The end of the test, with a power cut at 100 that was confirmed at 101. Takes the probe's lines, the machines that virtax
# lists, and how many machines worker-0 and worker-1 themselves run: "0 1" if left out, "?" for a worker that can't be asked.
gate1(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"
  OUT=$(mktemp -d -p "$DIR"); T=1; C=100; OFF=101; printf '%s\n' "$1" > $OUT/probe; machines="{\"machines\":[$2]}"; run=${3:-0 1}
  vx(){ echo "$machines"; }; sleep(){ :; }
  here(){ local n; case $1 in *.20) n=${run% *};; *) n=${run#* };; esac; [ "$n" != "?" ] || return 255; echo $n; }; S=here
  for piece in say end answers check-answer check-memory check-copies check-servers verdict; do . "$SCRIPTS/gate1/$piece.sh"; done
) | last_line; }
# Shows everything, and fails if the last line doesn't say how the test ended.
last_line(){ local all; all=$(cat); echo "$all"; case "$(tail -1 <<< "$all")" in *"GATE 1 PASSED"*) ;; *"GATE 1 FAILED"*) return 1;; *) echo "NO VERDICT in the last line"; return 1;; esac; }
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

# One piece from the middle of the test. $2 is what virtax answers, as the body of vx().
piece(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"
  OUT=$(mktemp -d -p "$DIR"); T=1 M=mch_1 PT=pnt_1 NET=net_1 PORT=prt_1 DEAD_LIMIT=1; echo "$before" > $OUT/probe
  P=power; power(){ echo off; }; eval "vx(){ $2; }"; sleep(){ command sleep 0.05; }
  for p in say end workers $1 verdict; do . "$SCRIPTS/gate1/$p.sh"; done
) | last_line; }
restored='case "$1 $2" in "point get") echo "{\"disks\":[{\"name\":\"boot\",\"disk\":\"d\"}]}";; *) echo "{\"id\":\"x\"}";; esac'
expect fails  "still doesn't say"        "virtax never says that worker-0 is dead" piece power-cut 'echo "{\"members\":[{\"name\":\"worker-0\",\"health\":\"alive\"}]}"'
expect passes "power off confirmed"      "virtax says that worker-0 is dead" piece power-cut 'echo "{\"members\":[{\"name\":\"worker-0\",\"health\":\"dead\"}]}"'
expect passes "restored on worker-1"     "a restore" piece restore "$restored"
expect fails  "record can't be removed"  "the old copy's record stays" piece restore '[ "$2" != remove ] || { echo "machine is busy" >&2; return 1; }; '"$restored"
expect fails  "GATE 1 FAILED"            "virtax refuses halfway" piece restore 'echo "error: no room left"; return 1'
stopped(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"; OUT=$(mktemp -d -p "$DIR")
  . "$SCRIPTS/gate1/say.sh"; . "$SCRIPTS/gate1/end.sh"; kill -TERM $BASHPID; sleep 5
) | last_line; }
expect fails  "GATE 1 FAILED"            "a test that somebody stops" stopped
