#!/bin/bash
# Starts the servers, sets up shared storage on ctl-0 and installs virtax.
set -euo pipefail
W=$HOME/cluster; cd $W; P=$HOME/scripts/power
step(){ echo "[$(date +%T)] $*"; }
S="ssh -i $W/id -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=3"
VER=0.1.23
step "start servers"; for n in ctl-0 worker-0 worker-1; do $P on $n >/dev/null; done
ready(){ until $S ubuntu@$1 true 2>/dev/null; do sleep 1; done; $S ubuntu@$1 'sudo cloud-init status --wait >/dev/null; uname -r; cloud-init status'; }
export -f ready; export S
pids=(); for a in 10 20 21; do timeout 540 bash -c "ready 10.77.0.$a" & pids+=($!); done
for p in "${pids[@]}"; do wait $p || { step "a server was not ready"; }; done
for a in 20 21; do $S ubuntu@10.77.0.$a 'ls /dev/kvm; free -m | sed -n 2p'; done

step "restart into the newest kernel"
newest(){ $S ubuntu@$1 'n=$(ls /lib/modules | sort -V | tail -1); [ "$n" = "$(uname -r)" ] || { echo "$(uname -r) to $n"; sudo systemd-run -q --on-active=1 systemctl reboot; }'; }
for a in 10 20 21; do newest 10.77.0.$a; done; sleep 8
for a in 10 20 21; do timeout 120 bash -c "ready 10.77.0.$a"; done
step "shared storage"
$S ubuntu@10.77.0.10 'sudo tee /usr/local/sbin/pool-target >/dev/null; sudo chmod +x /usr/local/sbin/pool-target
printf "[Unit]\nAfter=network-online.target\nWants=network-online.target\n[Service]\nType=oneshot\nRemainAfterExit=yes\nExecStart=/usr/local/sbin/pool-target\n[Install]\nWantedBy=multi-user.target\n" | sudo tee /etc/systemd/system/pool-target.service >/dev/null
sudo systemctl daemon-reload; sudo systemctl enable --now pool-target; sudo dmesg | grep -i nvmet | tail -3' <<'T'
#!/bin/bash
set -e
modprobe nvmet; modprobe nvmet-tcp
C=/sys/kernel/config/nvmet; Q=nqn.2026-12.resurgo:pool
[ -d $C/subsystems/$Q ] && exit 0
mkdir $C/subsystems/$Q; echo 1 > $C/subsystems/$Q/attr_allow_any_host
N=$C/subsystems/$Q/namespaces/1; mkdir $N
dev=$(lsblk -bdno NAME,SIZE | awk '$2==214748364800{print $1}')
echo -n /dev/$dev > $N/device_path; echo ce523a37-6d45-4c82-8c87-26be7a23ffe0 > $N/device_nguid; echo 1 > $N/enable
O=$C/ports/1; mkdir $O; echo tcp > $O/addr_trtype; echo ipv4 > $O/addr_adrfam; echo 10.77.0.10 > $O/addr_traddr; echo 4420 > $O/addr_trsvcid
ln -s $C/subsystems/$Q $O/subsystems/$Q
T

step "cluster file"
mkdir -p -m 700 ~/.ssh
cat > ~/.ssh/config.resurgo <<Y
Host 10.77.0.*
  User ubuntu
  IdentityFile $W/id
  StrictHostKeyChecking no
  UserKnownHostsFile /dev/null
  LogLevel ERROR
Y
grep -q config.resurgo ~/.ssh/config 2>/dev/null || { printf 'Include config.resurgo\n' | cat - ~/.ssh/config 2>/dev/null > /tmp/c || true; mv /tmp/c ~/.ssh/config; chmod 600 ~/.ssh/config; }
mkdir -p virtax && cd virtax
cat > cluster.toml <<Y
[release]
version = "$VER"
[cluster]
dead_after = 15
addresses = "10.128.0.0/12"
name_servers = ["1.1.1.1", "8.8.8.8"]
[[cluster.ranges]]
name = "ports"
use = "ports"
blocks = ["10.77.0.100/32"]
[cluster.worker]
outside = "eth0"
[cluster.worker.storage.target]
paths = ["10.77.0.10:4420"]
subsystem = "nqn.2026-12.resurgo:pool"
[cluster.worker.storage.pools.storage-1]
nguid = "ce523a37-6d45-4c82-8c87-26be7a23ffe0"
[[control]]
name = "ctl-0"
ssh = "ubuntu@10.77.0.10"
at = "10.77.0.10"
[[ingress]]
name = "ingress-0"
ssh = "ubuntu@10.77.0.10"
at = "10.77.0.11"
addresses = ["10.77.0.100"]
edge = ["eth0"]
[[worker]]
name = "worker-0"
ssh = "ubuntu@10.77.0.20"
at = "10.77.0.20"
[worker.storage.target]
host_nqn = "nqn.2014-08.resurgo:worker-0"
host_id = "9927973b-576a-4b2a-a9dc-46476fbd21e1"
[[worker]]
name = "worker-1"
ssh = "ubuntu@10.77.0.21"
at = "10.77.0.21"
[worker.storage.target]
host_nqn = "nqn.2014-08.resurgo:worker-1"
host_id = "4b1f0c2e-8d7a-4e95-b3c6-1a2d9e8f7c60"
Y
R=https://storage.googleapis.com/virtax-releases
if [ "$(cat .tools 2>/dev/null)" != $VER ]; then  # without VIRTAX_VERSION, both would be the latest release
  curl -fsSL $R/install-virtax-install.sh | VIRTAX_VERSION=$VER sh
  curl -fsSL $R/install-vx.sh | VIRTAX_VERSION=$VER sh
  echo $VER > .tools
fi
step "dry run"; ./virtax-install up cluster.toml --dry-run
step "install"; ./virtax-install up cluster.toml
export VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
~/.local/bin/vx node list; step "done"
