# Restarts each server that has a newer kernel than the one it runs. virtax needs 6.17 or later.
step "restart into the newest kernel"
newest(){ $S ubuntu@$1 'n=$(ls /lib/modules | sort -V | tail -1); [ "$n" = "$(uname -r)" ] || { echo "$(uname -r) to $n"; sudo systemd-run -q --on-active=1 systemctl reboot; }'; }
runs_newest(){ until $S ubuntu@$1 '[ "$(uname -r)" = "$(ls /lib/modules | sort -V | tail -1)" ]' 2>/dev/null; do sleep 1; done; }; export -f runs_newest
for a in 10 20 21; do newest 10.77.0.$a; done
for a in 10 20 21; do      # a server that is slow to restart still answers for a while, with the old kernel
  timeout ${KERNEL_LIMIT:-120} bash -c "runs_newest 10.77.0.$a" || { step "NOT READY: ${NAME[a]} doesn't run its newest kernel"; exit 1; }
done
all_ready 120
