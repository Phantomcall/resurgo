# Removes the old copy's record, starts a new copy on worker-1, and moves the public address to it.
D=$(vx disk copy "$(vx point get $PT --json | jq -r '.disks[]|select(.name=="boot").disk')" --name boot2-$T --json | jq -r .id); say "disk copied"
vx machine stop $M --force 2>&1 | tee -a $OUT/log; 
i=0; until vx machine remove $M 2>$OUT/rm.err; do      # while it is there, worker-0 could start the old copy again
  i=$((i+1)); [ $i -lt 40 ] || { say "the old copy's record can't be removed: $(tail -1 $OUT/rm.err)"; exit 1; }
  sleep 0.25
done; say "old record removed"
M2=$(vx machine create $D --point $PT --name shop-$T --on worker-1 --net eth0=$NET --wait --json | jq -r .id); say "restored on worker-1 as $M2"
vx port route $PORT --to $M2:eth0:8080 >/dev/null; say "port moved"
