pkill -x go-2.sh; pkill -x next.sh; pkill -x all.sh; pkill -f "^python3 pool.py"; sleep 0.3
export PATH=$HOME/.local/bin:$PATH VIRTAX_API=10.77.0.10 VIRTAX_API_KEY=$(cat ~/cluster/virtax/.virtax-state/api-key)
pgrep -x resurgo >/dev/null && echo "Lifeline still runs"; H=$(ls -d ~/lab/results/pool-fill*/ | tail -1); n=$(grep -c '"ok"' $H/history.jsonl); echo "confirmed writes so far: $n"
t=$(date +%s); ~/scripts/power off worker-0; echo "[$(date +%T)] POWER CUT on worker-0"
for i in $(seq 40); do sleep 1; m=$(grep -c '"ok"' $H/history.jsonl); [ $m -gt $n ] && { echo "writes confirmed again after $(( $(date +%s)-t )) s"; break; }; done; [ $m -gt $n ] || echo "no confirmed write in 40 s"
tail -6 $H/lifeline.log | cut -c1-330; vx machine list; vx cluster pool
