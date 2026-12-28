# Makes a disk and the first settings for each server, and the shared storage's disk for ctl-0.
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
  # Ubuntu must not update itself in the middle of a test.
  - {path: /etc/apt/apt.conf.d/99-no-automatic-updates, content: "APT::Periodic::Enable \"0\";\n"}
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
[ -f pool.raw ] || truncate -s $POOL pool.raw
