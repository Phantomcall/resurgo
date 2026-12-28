# bash -l stop.sh <name> <INT|KILL> <seed>: a run whose Quorum gets that signal as soon as virtax has begun the new copy
export PATH=$HOME/.cargo/bin:$HOME/.local/bin:$PATH; N=$1 HOW=$2 SEED=$3; L=~/logs/m5
export VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat ~/cluster/virtax/.virtax-state/api-key)"
say(){ echo "[$(date +%T.%3N)] $*"; }
all(){ for k in machine disk point network port; do vx $k list --json | jq -r --arg k $k '.[$k+"s"][]|"\($k) \(.id) \(.name // "") \(.labels // {}|tojson)"'; done | sort; }
ours(){ vx machine list --json | jq -r --arg r "$R" '[.machines[]|select(.name==$r)|"\(.id) on \(.on) \(.phase)\(if .labels["resurgo/recovery"] then " (new copy)" else "" end)"]|join(", ")'; }
kernel(){ for ip in 20 21; do ssh -n -i ~/cluster/id -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=3 ubuntu@10.77.0.$ip 'echo "$(hostname): $(sudo -n ls /sys/kernel/debug/kvm | grep -cE "^[0-9]+-") machines in its kernel"'; done; }
left(){ all > $L/$N.$1; diff $L/$N.before $L/$N.$1 && echo "nothing left behind or missing"; }
q(){ env -u VIRTAX_API -u VIRTAX_API_KEY target/release/quorum "$@"; }
all > $L/$N.before; kernel; cd ~/resurgo
env -u VIRTAX_API -u VIRTAX_API_KEY target/release/quorum run --fault power --seed $SEED > $L/$N.out 2>&1 & Q=$!
for i in $(seq 100); do R=$(grep -oE 'r-[0-9]{8}-[0-9]{6}' $L/$N.out | head -1); [ -n "$R" ] && break; sleep 0.1; done; say "run $R, Quorum is process $Q"
end=$((SECONDS+80)); seen=; while [ $SECONDS -lt $end ] && kill -0 $Q 2>/dev/null; do seen=$(ours); [[ $seen == *"(new copy)"* ]] && break; seen=; sleep 0.02; done
kill -$HOW $Q; say "sent $HOW. In virtax at that moment: ${seen:-NO NEW COPY WAS SEEN}"
for i in $(seq 12); do say "  $(ours)"; sleep 0.25; done
if [ $HOW = KILL ]; then
  wait $Q 2>/dev/null; say "still running: $(pgrep -af 'release/(resurgo|quorum)' | cut -c1-90 | tr '\n' ';')"
  say "quorum clean, first try:"; q clean $R 2>&1; echo "  exit $?"
  P=$(pgrep -f "release/resurgo --config .*$R"); say "stopping the Lifeline that was left: $P"; [ -n "$P" ] && kill -TERM $P; for i in $(seq 100); do pgrep -f "release/resurgo --config .*$R" > /dev/null || break; sleep 0.1; done
  say "in virtax: $(ours)"; say "quorum clean, second try:"; q clean $R 2>&1; say "  exit $?"
else wait $Q; say "Quorum ended with $?"; fi
say "right after:"; left after; kernel; sleep 60; say "a minute later:"; left later; kernel
for x in ctl-0 worker-0 worker-1; do echo "$x $(~/scripts/power status $x)"; done; pgrep -af 'release/(resurgo|quorum)' || echo "no Quorum or Lifeline left running"
echo "== Quorum said"; cat $L/$N.out; echo "== saved"; ls results/$R; cat results/$R/broke-off* 2>/dev/null; echo "== Lifeline's log"; cut -c12-220 results/$R/lifeline.log | tail -9; ls ~/cluster/quorum | wc -l; echo FINISHED
