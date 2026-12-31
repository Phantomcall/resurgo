# The check of the host. This "host" is good in every way, except for what $1 changes about it.
host(){ (
  set -euo pipefail
  HOME=$(mktemp -d -p "$DIR"); . "$SCRIPTS/lib/common.sh"; . "$SCRIPTS/lib/host.sh"
  uname(){ echo x86_64; }; sudo(){ :; }; has_kvm(){ :; }; free_memory(){ echo 30; }; free_disk(){ echo 100; }; servers_run(){ false; }; other_bridge(){ false; }
  cluster(){ mkdir -p $W/virtax/.virtax-state; touch $W/ctl-0.qcow2; free_memory(){ echo 9; }; servers_run(){ :; }; }   # its own servers run
  MEMORY=20; eval "$1"; check_host; echo "went on"
) }
expect passes "went on"                    "a good host" host ''
expect fails  "x86-64"                     "a host with another processor" host 'uname(){ echo aarch64; }'
expect fails  "/dev/kvm"                   "a host without virtualization" host 'has_kvm(){ false; }'
nested(){ ( . "$SCRIPTS/lib/host.sh"; d=$(mktemp -d -p "$DIR"); KVM=/dev/null NESTED="$d/intel $d/amd"; [ -z "$1" ] || echo "$2" > $d/$1; has_kvm ) }
expect passes ""                           "an Intel host with nested virtualization" nested intel Y
expect passes ""                           "an AMD host with nested virtualization" nested amd 1
expect fails  ""                           "a host with nested virtualization turned off" nested intel N
expect fails  ""                           "a host that doesn't say whether it has it" nested '' ''
expect fails  "sudo without"               "a host where sudo asks for a password" host 'sudo(){ false; }'
expect fails  "free memory, and has 19"    "a host with too little memory" host 'free_memory(){ echo 19; }'
expect passes "went on"                    "the same host, for a small cluster" host 'free_memory(){ echo 12; }; MEMORY=12'
expect fails  "12 GB of free memory"       "a host that is too small even for that" host 'free_memory(){ echo 11; }; MEMORY=12'
expect fails  "free disk, and has 14"      "a host with too little disk" host 'free_disk(){ echo 14; }'
expect fails  "bridge br0"                 "a host with a br0 of something else" host 'other_bridge(){ :; }'
expect fails  "another cluster still run"  "a renamed cluster whose servers still run" host 'servers_run(){ :; }'
expect fails  "isn't virtax"               "a cluster of another version is there" host 'cluster; echo 0.1.21 > $W/virtax/.tools'
expect fails  "isn't virtax"               "a cluster that doesn't say its version is there" host 'cluster'
expect passes "went on"                    "a cluster of this version is there" host 'cluster; echo $VER > $W/virtax/.tools; truncate -s $POOL $W/pool.raw'
expect fails  "less than 2T"               "a cluster with the storage of before" host 'cluster; echo $VER > $W/virtax/.tools; truncate -s 200G $W/pool.raw'

# A br0 that is there already. $1 is its address.
bridge(){ ( . "$SCRIPTS/lib/host.sh"; ip(){ case "$*" in "link show br0") [ -n "$1" ] && [ "$address" != none ];; *) echo "    inet $address scope global br0";; esac; }; address=$1; ! other_bridge ) }
expect passes ""                           "no br0" bridge none
expect passes ""                           "the cluster's own br0" bridge 10.77.0.1/24
expect fails  ""                           "a br0 of something else" bridge 192.168.1.5/24
