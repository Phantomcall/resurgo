# Check 1: the machine answers again. Only questions sent after the power was off count: the old copy may answer until then.
for i in $(seq 100); do A=$(first_after $OUT/probe $OFF); [ -n "$A" ] && break; sleep 0.2; done
if [ -n "$A" ]; then say "ANSWERS AGAIN after $(echo "${A%% *}-$C" | bc)s: $A"
else fail "the machine never answered again. The last thing the probe got: $(tail -1 $OUT/probe)"; fi
