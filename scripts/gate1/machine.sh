# Starts the machine on worker-0, and gives it a public address.
say "making the machine on worker-0"
BOOT=$(vx disk from-image docker.io/library/python:3.13-alpine --name boot-$T --json | jq -r .id); vx disk wait $BOOT >/dev/null
M=$(vx machine create $BOOT --name shop-$T --cpus 1 --memory 512M --on worker-0 --net eth0=$NET --wait --json -- python3 -c "$(cat "$SCRIPTS/gate1/app.py")" | jq -r .id)
PORT=$(vx port allocate $RANGE tcp --to $M:eth0:8080 --name shop-$T --json | tee $OUT/port.json | jq -r .id)
vx port get $PORT | tee $OUT/port.txt
ADDR=$(grep -oE '10\.77\.0\.100:[0-9]+' $OUT/port.txt | head -1)
[ -n "$ADDR" ] || { N=$(jq -r '.. | .port? // empty | numbers' $OUT/port.json | head -1); ADDR=10.77.0.100:$N; }
