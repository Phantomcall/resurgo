# Cuts worker-0's power, and goes on only when virtax says dead and the power is really off.
say "last answer before: $(tail -1 $OUT/probe)"
C=$(now); $P off worker-0 >/dev/null; OFF=$(now); say "POWER CUT on worker-0"
until [ "$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')" = dead ]; do sleep 0.25; done
say "virtax says dead after $(echo "$(now)-$C" | bc)s"; sleep 2
[ "$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')" = dead ] || { say "back again"; exit 1; }
[ "$($P off worker-0; )" = off ] && [ "$($P status worker-0)" = off ] || { say "cannot confirm power off"; exit 1; }
say "power off confirmed"
