# Single pieces from the middle of the test, such as power-cut. $1 is the piece, $2 what virtax answers, as the body of vx(),
# and $3 what "power status" says: off, if left out.
piece(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"
  OUT=$(mktemp -d -p "$DIR"); T=1 M=mch_1 PT=pnt_1 NET=net_1 PORT=prt_1 DEAD_LIMIT=1; echo '99.5 {"counter": 68, "boot": "aa"}' > $OUT/probe
  P=power; says=${3:-off}; power(){ [ $1 = status ] && echo $says || echo off; }; eval "vx(){ $2; }"; sleep(){ command sleep 0.001; }
  for p in say end workers $1 verdict; do . "$SCRIPTS/gate1/$p.sh"; done
) | last_line; }
restored='case "$1 $2" in "point get") echo "{\"disks\":[{\"name\":\"boot\",\"disk\":\"d\"}]}";; *) echo "{\"id\":\"x\"}";; esac'
both(){ printf '{"members":[{"kind":"worker","name":"worker-0","health":"%s"},{"kind":"worker","name":"worker-1","health":"%s"}]}' $1 $2; }      # <worker-0's health> <worker-1's>
nth(){ echo >> $OUT/asked; [ $(wc -l < $OUT/asked) = $1 ]; }      # <n>: is this the nth question?
expect passes "0 of 100"                 "a quiet cluster" piece quiet 'both alive alive' on
expect fails  "worker-0 is off. Turn it on with: power on worker-0"  "a worker that an earlier test left off a moment ago" piece quiet 'both alive alive' off
expect fails  "virtax says that worker-0 is dead"  "a worker that is on, but dead to virtax" piece quiet 'both dead alive' on
expect fails  "1 of 100"                 "one false alarm" piece quiet 'if nth 50; then both dead alive; else both alive alive; fi' on
expect fails  "still doesn't say"        "virtax never says that worker-0 is dead" piece power-cut 'both alive alive'
expect passes "power off confirmed"      "virtax says that worker-0 is dead" piece power-cut 'both dead alive'
expect fails  "worker-0 is back again"   "worker-0 is dead only for a moment" piece power-cut 'if nth 1; then both dead alive; else both alive alive; fi'
expect fails  "cannot confirm power off" "a power cut that can't be confirmed" piece power-cut 'both dead alive' unknown
expect passes "worker-0 is alive"        "worker-0 comes back" piece return 'both alive alive'
expect fails  "did not come back"        "worker-0 never comes back" piece return 'both dead alive'
expect passes "restored on worker-1"     "a restore" piece restore "$restored"
expect fails  "record can't be removed"  "the old copy's record stays" piece restore '[ "$2" != remove ] || { echo "machine is busy" >&2; return 1; }; '"$restored"
expect fails  "GATE 1 FAILED"            "virtax refuses halfway" piece restore 'echo "error: no room left"; return 1'
stopped(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"; OUT=$(mktemp -d -p "$DIR")
  . "$SCRIPTS/gate1/say.sh"; . "$SCRIPTS/gate1/end.sh"; kill -TERM $BASHPID; sleep 5
) | last_line; }
expect fails  "GATE 1 FAILED"            "a test that somebody stops" stopped
