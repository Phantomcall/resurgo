# Restarts each server that has a newer kernel than the one it runs. virtax needs 6.17 or later.
step "restart into the newest kernel"
newest(){ $S ubuntu@$1 'n=$(ls /lib/modules | sort -V | tail -1); [ "$n" = "$(uname -r)" ] || { echo "$(uname -r) to $n"; sudo systemd-run -q --on-active=1 systemctl reboot; }'; }
for a in 10 20 21; do newest 10.77.0.$a; done; sleep 8
for a in 10 20 21; do timeout 120 bash -c "ready 10.77.0.$a"; done
