# Watches a healthy cluster for 20 seconds. A worker that looks dead now would be a false alarm.
health(){ vx node list --json | jq -r '[.members[]|select(.kind=="worker").health]|unique|join(",")'; }
for i in $(seq 60); do [ "$(health)" = alive ] && break; sleep 1; done
F=0; for i in $(seq 100); do [ "$(health)" = alive ] || F=$((F+1)); sleep 0.2; done
say "false alarms in 20+ quiet seconds: $F of 100 checks"; [ $F = 0 ] || exit 1
