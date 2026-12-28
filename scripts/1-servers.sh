#!/bin/bash
# Builds three virtual servers on this host: ctl-0, worker-0, worker-1.
set -euo pipefail
W=$HOME/cluster; mkdir -p $W && cd $W
step(){ echo "[$(date +%T)] $*"; }

step "packages"
export DEBIAN_FRONTEND=noninteractive
if ! command -v qemu-system-x86_64 >/dev/null || ! command -v cloud-localds >/dev/null; then
  sudo apt-get update -q >/dev/null
  sudo apt-get install -y -q --no-install-recommends qemu-system-x86 qemu-utils cloud-image-utils >/dev/null
fi
step "ubuntu image"
U=https://cloud-images.ubuntu.com/releases/26.04/release
I=ubuntu-26.04-server-cloudimg-amd64.img
[ -f $I ] || { curl -fsSL $U/SHA256SUMS -o SUMS; curl -fsSL $U/$I -o $I.part; mv $I.part $I; }
grep "[ *]$I\$" SUMS | sha256sum -c -
[ -f id ] || ssh-keygen -q -t ed25519 -N '' -f id

step "network"
if ! ip link show br0 >/dev/null 2>&1; then
  sudo ip link add br0 type bridge; sudo ip addr add 10.77.0.1/24 dev br0; sudo ip link set br0 up
fi
sudo sysctl -qw net.ipv4.ip_forward=1
OUT=$(ip route show default | awk '{print $5; exit}')
r(){ sudo iptables "$@"; }
r -t nat -C POSTROUTING -s 10.77.0.0/24 ! -d 10.77.0.0/24 -j MASQUERADE 2>/dev/null || r -t nat -A POSTROUTING -s 10.77.0.0/24 ! -d 10.77.0.0/24 -j MASQUERADE
r -C FORWARD -i br0 -j ACCEPT 2>/dev/null || r -I FORWARD -i br0 -j ACCEPT
r -C FORWARD -o br0 -j ACCEPT 2>/dev/null || r -I FORWARD -o br0 -j ACCEPT

step "disks"
make_vm(){ # name lastbyte
  local n=$1 b=$2
  [ -f $n.qcow2 ] || qemu-img create -q -f qcow2 -F qcow2 -b $I $n.qcow2 30G
  cat > $n.user <<Y
#cloud-config
hostname: $n
ssh_authorized_keys: ["$(cat id.pub)"]
package_update: true
packages: [linux-image-generic, linux-headers-generic]
bootcmd: ["sysctl -w net.ipv4.conf.all.rp_filter=2"]
write_files:
  - {path: /etc/sysctl.d/99-rp.conf, content: "net.ipv4.conf.all.rp_filter=2\n"}
Y
  local extra=""; [ $n = ctl-0 ] && extra=", 10.77.0.11/24, 10.77.0.100/24"
  cat > $n.net <<Y
version: 2
ethernets:
  eth0:
    match: {macaddress: "52:54:00:77:00:$b"}
    set-name: eth0
    addresses: [10.77.0.$b/24$extra]
    routes: [{to: default, via: 10.77.0.1}]
    nameservers: {addresses: [1.1.1.1, 8.8.8.8]}
Y
  cloud-localds -N $n.net $n.seed $n.user
}
make_vm ctl-0 10; make_vm worker-0 20; make_vm worker-1 21
# The shared storage. Only what is written takes room on this host. Snapshots fill it: see README.md.
[ -f pool.raw ] || truncate -s 2T pool.raw
step "done"
