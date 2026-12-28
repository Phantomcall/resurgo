# Makes the private network 10.77.0.x, and lets the servers reach the internet through this host.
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
