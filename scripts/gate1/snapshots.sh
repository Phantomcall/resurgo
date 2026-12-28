# Takes three snapshots. The last one is restored later.
for i in 1 2 3; do
  a=$(now); PT=$(vx machine capture $M --name shop-$T-$i --json | jq -r .id); vx point wait $PT >/dev/null
  say "snapshot $i ready after $(echo "$(now)-$a" | bc)s"; sleep 2
done
