# Cuts worker-0's power, and goes on only when virtax says dead and the power is really off.
say "last answer before: $(tail -1 $OUT/probe)"
C=$(now); $P off worker-0 >/dev/null; OFF=$(now); say "POWER CUT on worker-0"
end=$((SECONDS + ${DEAD_LIMIT:-60}))      # it takes virtax about 10 seconds
until [ "$(health_of worker-0)" = dead ]; do
  [ $SECONDS -lt $end ] || { say "virtax still doesn't say that worker-0 is dead"; exit 1; }
  sleep 0.25
done
say "virtax says dead after $(echo "$(now)-$C" | bc)s"; sleep 2
[ "$(health_of worker-0)" = dead ] || { say "worker-0 is back again"; exit 1; }
[ "$($P off worker-0; )" = off ] && [ "$($P status worker-0)" = off ] || { say "cannot confirm power off"; exit 1; }
say "power off confirmed"
