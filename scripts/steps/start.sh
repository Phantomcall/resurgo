# Turns the three servers on, and waits until each has finished its first start.
step "start servers"; for n in ctl-0 worker-0 worker-1; do $P on $n >/dev/null; done
ready(){ until $S ubuntu@$1 true 2>/dev/null; do sleep 1; done; $S ubuntu@$1 'sudo cloud-init status --wait >/dev/null; uname -r; cloud-init status'; }
export -f ready; export S
pids=(); for a in 10 20 21; do timeout 540 bash -c "ready 10.77.0.$a" & pids+=($!); done
for p in "${pids[@]}"; do wait $p || { step "a server was not ready"; }; done
for a in 20 21; do $S ubuntu@10.77.0.$a 'ls /dev/kvm; free -m | sed -n 2p'; done
