#!/bin/bash
# Gate 1: protect one machine by hand, kill its server, restore it on the other one.
set -euo pipefail
cd $HOME/cluster/virtax; export PATH=$HOME/.local/bin:$PATH
export VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
P=$HOME/scripts/power; T=$(date +%H%M%S); OUT=$HOME/cluster/results/$T; mkdir -p $OUT
now(){ date +%s.%N; }; say(){ echo "[$(date +%T.%3N)] $*" | tee -a $OUT/log; }
cat > app.py <<'PY'
import http.server,json,threading,time,os
n=0; boot=os.urandom(4).hex()
def tick():
    global n
    while True: time.sleep(.1); n+=1
threading.Thread(target=tick,daemon=True).start()
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        b=json.dumps({"counter":n,"boot":boot}).encode()
        s.send_response(200); s.send_header("Content-Length",str(len(b))); s.end_headers(); s.wfile.write(b)
    def log_message(*a): pass
http.server.ThreadingHTTPServer(("",8080),H).serve_forever()
PY
RANGE=$(vx range list --json | jq -r '.ranges[]|select(.use=="ports").name' | head -1)
NET=$(vx network create --name net-$T --json | jq -r .id)
health(){ vx node list --json | jq -r '[.members[]|select(.kind=="worker").health]|unique|join(",")'; }
for i in $(seq 60); do [ "$(health)" = alive ] && break; sleep 1; done
F=0; for i in $(seq 100); do [ "$(health)" = alive ] || F=$((F+1)); sleep 0.2; done
say "false alarms in 20+ quiet seconds: $F of 100 checks"; [ $F = 0 ] || exit 1
say "making the machine on worker-0"
BOOT=$(vx disk from-image docker.io/library/python:3.13-alpine --name boot-$T --json | jq -r .id); vx disk wait $BOOT >/dev/null
M=$(vx machine create $BOOT --name shop-$T --cpus 1 --memory 512M --on worker-0 --net eth0=$NET --wait --json -- python3 -c "$(cat app.py)" | jq -r .id)
PORT=$(vx port allocate $RANGE tcp --to $M:eth0:8080 --name shop-$T --json | tee $OUT/port.json | jq -r .id)
vx port get $PORT | tee $OUT/port.txt
ADDR=$(grep -oE '10\.77\.0\.100:[0-9]+' $OUT/port.txt | head -1)
[ -n "$ADDR" ] || { N=$(jq -r '.. | .port? // empty | numbers' $OUT/port.json | head -1); ADDR=10.77.0.100:$N; }
say "watching http://$ADDR"
( while :; do echo "$(now) $(curl -s -m 1 http://$ADDR/ || echo none)"; sleep 0.2; done > $OUT/probe ) & PROBE=$!
trap 'kill $PROBE 2>/dev/null' EXIT
for i in $(seq 60); do grep -q counter $OUT/probe && break; sleep 0.5; done
grep -q counter $OUT/probe || { say "the machine never answered"; exit 1; }
for i in 1 2 3; do
  a=$(now); PT=$(vx machine capture $M --name shop-$T-$i --json | jq -r .id); vx point wait $PT >/dev/null
  say "snapshot $i ready after $(echo "$(now)-$a" | bc)s"; sleep 2
done
say "last answer before: $(tail -1 $OUT/probe)"
C=$(now); $P off worker-0 >/dev/null; say "POWER CUT on worker-0"
until [ "$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')" = dead ]; do sleep 0.25; done
say "virtax says dead after $(echo "$(now)-$C" | bc)s"; sleep 2
[ "$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')" = dead ] || { say "back again"; exit 1; }
[ "$($P off worker-0; )" = off ] && [ "$($P status worker-0)" = off ] || { say "cannot confirm power off"; exit 1; }
say "power off confirmed"
D=$(vx disk copy "$(vx point get $PT --json | jq -r '.disks[]|select(.name=="boot").disk')" --name boot2-$T --json | jq -r .id); say "disk copied"
vx machine stop $M --force 2>&1 | tee -a $OUT/log; 
for i in $(seq 40); do vx machine remove $M 2>$OUT/rm.err && break; sleep 0.25; done; say "old record removed: $(tail -1 $OUT/rm.err)"
M2=$(vx machine create $D --point $PT --name shop-$T --on worker-1 --net eth0=$NET --wait --json | jq -r .id); say "restored on worker-1 as $M2"
vx port route $PORT --to $M2:eth0:8080 >/dev/null; say "port moved"
for i in $(seq 100); do L=$(tail -1 $OUT/probe); [[ $L == *counter* ]] && awk -v c=$C -v t=${L%% *} 'BEGIN{exit !(t>c+1)}' && break; sleep 0.2; done
say "ANSWERS AGAIN after $(echo "${L%% *}-$C" | bc)s: $L"
sleep 2; say "turning worker-0 back on"; $P on worker-0 >/dev/null
for i in $(seq 90); do [ "$(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')" = alive ] && break; sleep 1; done
say "worker-0 is $(vx node list --json | jq -r '.members[]|select(.name=="worker-0").health')"; sleep 10
vx machine list | tee -a $OUT/log; say "now: $(tail -1 $OUT/probe)"
