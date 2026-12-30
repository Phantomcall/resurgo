#!/bin/bash
# A firewall drops port 9: first on the worker that runs shop, then on the spare one. After each, a real power cut.
cd ~/readme/resurgo || exit 1; exec > ~/wall2.log 2>&1
say(){ echo "[$(date -u +%T.%3N)] $*"; }
export PATH=$HOME/.local/bin:$PATH VIRTAX_API=10.77.0.10; VIRTAX_API_KEY=$(cat ~/cluster/virtax/.virtax-state/api-key); export VIRTAX_API_KEY
ip(){ case $1 in worker-0) echo 10.77.0.20;; worker-1) echo 10.77.0.21;; esac; }
on(){ local w=$1; shift; ssh -i ~/cluster/id -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=3 "${U:-ubuntu}@$(ip "$w")" "$@"; }
address(){ local m; m=$(vx machine list --json | jq -r '.machines[]|select(.name=="shop").id' | tail -1); vx port list --json | jq -r --arg m "$m" '.ports[]|select(.to.machine==$m)|"\(.address):\(.port)"' | head -1; }
logins(){ local ok=0; for _ in 1 2 3 4 5; do on "$1" true && ok=$((ok+1)); done; say "logins on $1: $ok of 5"; }
cat > ~/gap.py <<'P'
import sys, time, urllib.request, json
last=None; worst=0; boots=[]; end=time.time()+float(sys.argv[2]); stop=sys.argv[3]
import os
while time.time()<end and not os.path.exists(stop):
    try:
        got=json.load(urllib.request.urlopen(f"http://{sys.argv[1]}/memory",timeout=0.3)); now=time.time()
        if last and now-last>worst: worst=now-last; at=last
        b=got.get("boot") or got.get("boot_id") or got.get("started_at")
        if b not in boots: boots.append(b)
        last=now
    except Exception: pass
    time.sleep(0.05)
print(f"longest gap {worst:.2f} s, from {time.strftime('%T',time.gmtime(at))}; {len(boots)} boot(s) of the service seen")
P
watch(){ rm -f ~/gap.stop; python3 ~/gap.py "$(address)" 200 ~/gap.stop & G=$!; }
unwatch(){ touch ~/gap.stop; wait $G; }
case_(){ # <walled worker>
  say "=== port 9 dropped on $1; shop runs on worker-0"
  bash ~/stage.sh up > ~/stage-up.log 2>&1 || { tail -5 ~/stage-up.log; exit 1; }
  : > ~/stage/mark; local from; from=$(wc -l < ~/stage/resurgo.log)
  watch; sleep 2
  on "$1" sudo iptables -I INPUT -s 10.77.0.1 -p tcp --dport 9 -j DROP; say "firewall on"
  sleep 15; say "power of worker-0: $(~/scripts/power status worker-0), worker-1: $(~/scripts/power status worker-1)"; unwatch
  logins "$1"; target/release/resurgo --config ~/stage/resurgo.toml status 2>&1 | head -5
  watch; sleep 2; ~/scripts/power off worker-0 > /dev/null; say "POWER CUT on worker-0"; sleep "$2"; unwatch
  tail -n +$((from+1)) ~/stage/resurgo.log | sed 's/\x1b\[[0-9;]*m//g' | cut -c12-260
}
for w in worker-0 worker-1; do ~/scripts/power on $w > /dev/null; done
for w in worker-0 worker-1; do for _ in $(seq 60); do on $w true && break; sleep 1; done
  on $w 'while sudo iptables -D INPUT -s 10.77.0.1 -p tcp --dport 9 -j DROP 2>/dev/null; do :; done; echo "$(hostname): $(sudo iptables -S INPUT | grep -c "dport 9") rules for port 9"'; done
case_ worker-0 24
for w in worker-1; do on $w 'echo "$(hostname): $(sudo iptables -S INPUT | grep -c "dport 9") rules for port 9"'; done
bash ~/stage.sh down | tail -1
say "all done"
