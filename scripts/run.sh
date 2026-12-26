# removes only the machines these tests made, then runs one test
cd ~/cluster/virtax; export PATH=$HOME/.local/bin:$PATH VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
for m in $(vx machine list --json | jq -r '.machines[]|select(.name|startswith("shop-")).id'); do vx machine stop $m --force; for i in 1 2 3 4 5 6; do vx machine remove $m --disks all && break; sleep 0.5; done; done >/dev/null 2>&1
exec ~/scripts/3-gate1.sh > ~/cluster/3.log 2>&1 < /dev/null
