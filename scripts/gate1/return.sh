# Turns worker-0 on again. The old copy must not come back with it.
sleep 2; say "turning worker-0 back on"; $P on worker-0 >/dev/null
for i in $(seq 90); do [ "$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')" = alive ] && break; sleep 1; done
W0=$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health'); say "worker-0 is $W0"
[ "$W0" = alive ] || fail "worker-0 did not come back, so the old copy had no chance to return either"
sleep 10
