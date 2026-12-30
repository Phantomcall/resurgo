#!/bin/bash
# After Quorum's runs: a worker that loses power and is on again after a moment. Does shop keep its memory?
L=~/cu-logs/quick.log; : > $L; exec >> $L 2>&1; . ~/.cargo/env; cd ~/readme/resurgo
until grep -q "all done" ~/cu-logs/state; do sleep 1; done; while pgrep -x quorum > /dev/null; do sleep 1; done
export PATH=$HOME/.local/bin:$PATH VIRTAX_API=10.77.0.10 VIRTAX_API_KEY=$(cat ~/cluster/virtax/.virtax-state/api-key); P=scripts/power
addr(){ m=$(vx machine list --json | jq -r '.machines[]|select(.name=="shop").id' | tail -1); vx port list --json | jq -r --arg m "$m" '.ports[]|select(.to.machine==$m)|"\(.address):\(.port)"' | head -1; }
for pause in 0.3 1 1; do
  ~/stage.sh up > ~/cu-logs/up.log 2>&1 || { echo "not ready"; tail -8 ~/cu-logs/up.log; break; }
  a=$(addr); w=$(curl -s http://127.0.0.1:7600/v1/status | jq -r '.machines[]|select(.name=="shop").worker'); before=$(curl -s -m 1 http://$a/memory); t0=$(date +%s.%N)
  $P off $w > /dev/null; sleep $pause; $P on $w > /dev/null; t1=$(date +%s.%N)
  for i in $(seq 600); do after=$(curl -s -m 0.3 http://$a/memory); [ -n "$after" ] && break; sleep 0.1; done; t2=$(date +%s.%N)
  echo "== $w off for $(echo "$t1-$t0" | bc | cut -c1-5) s (pause $pause). Answers again after $(echo "$t2-$t0" | bc | cut -c1-5) s"
  echo "   before $before"; echo "   after  $after"; echo "   power of $w now: $($P status $w)"
  sleep 6; curl -s http://127.0.0.1:7600/v1/status | jq -c '.machines[]|{name,worker,state,warning}'; grep -h "suspected\|does not answer\|too long\|recovered\|ALERT" ~/stage/resurgo.log | tail -4 | cut -c1-220
done
~/stage.sh down; echo "quick done"
