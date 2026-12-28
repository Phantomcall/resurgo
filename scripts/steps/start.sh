# Turns the three servers on, and waits until each has finished its first start.
step "start servers"; for n in ctl-0 worker-0 worker-1; do $P on $n >/dev/null; done
all_ready 540
for a in 20 21; do
  $S ubuntu@10.77.0.$a 'test -c /dev/kvm && free -m | sed -n 2p' ||
    { step "NOT READY: ${NAME[a]} has no /dev/kvm, so it can't run machines, or it can't be reached"; exit 1; }
done
