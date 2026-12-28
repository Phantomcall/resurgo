# Asks the machine every 0.2 seconds until the test ends, and writes down each answer.
say "watching http://$ADDR"
( while :; do echo "$(now) $(curl -s -m 1 http://$ADDR/ || echo none)"; sleep 0.2; done > $OUT/probe ) & PROBE=$!
trap 'kill $PROBE 2>/dev/null' EXIT
for i in $(seq 60); do grep -q counter $OUT/probe && break; sleep 0.5; done
grep -q counter $OUT/probe || { say "the machine never answered"; exit 1; }
