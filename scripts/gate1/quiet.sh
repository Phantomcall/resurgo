# Watches a healthy cluster for 20 seconds. A worker that looks dead now, with its power on, would be a false alarm.
off=
for w in worker-0 worker-1; do      # a test that stopped halfway leaves worker-0 off, and virtax only notices after 10 seconds
  power=$($P status $w); [ "$power" = on ] || { say "$w is $power. Turn it on with: $P on $w"; off=yes; }
done
[ -z "$off" ] || exit 1
for i in $(seq 60); do [ "$(health)" = alive ] && break; sleep 1; done
[ "$(health)" = alive ] || { say "both are on, but virtax says that worker-0 is $(health_of worker-0) and worker-1 is $(health_of worker-1)"; exit 1; }
F=0; for i in $(seq 100); do [ "$(health)" = alive ] || F=$((F+1)); sleep 0.2; done
say "false alarms in 20+ quiet seconds: $F of 100 checks"; [ $F = 0 ] || exit 1
