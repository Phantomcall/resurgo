# Watches a healthy cluster for 20 seconds. A worker that looks dead now would be a false alarm.
for i in $(seq 60); do [ "$(health)" = alive ] && break; sleep 1; done
if [ "$(health)" != alive ]; then      # a test that stopped halfway leaves worker-0 off
  for w in worker-0 worker-1; do
    h=$(health_of $w); [ "$h" = alive ] || say "$w is ${h:-unknown to virtax}. If it is off, turn it on with: $P on $w"
  done
  exit 1
fi
F=0; for i in $(seq 100); do [ "$(health)" = alive ] || F=$((F+1)); sleep 0.2; done
say "false alarms in 20+ quiet seconds: $F of 100 checks"; [ $F = 0 ] || exit 1
