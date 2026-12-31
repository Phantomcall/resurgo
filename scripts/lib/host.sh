# Checks that this host can hold the cluster, before anything on it is changed. build.sh loads this.
KVM=/dev/kvm; NESTED="/sys/module/kvm_intel/parameters/nested /sys/module/kvm_amd/parameters/nested"      # Intel or AMD
has_kvm(){ [ -e $KVM ] && grep -qs '^[Y1]' $NESTED; }      # one of them has to say yes: no answer isn't a yes
free_memory(){ awk '/^MemAvailable/ {print int($2 / 1048576)}' /proc/meminfo; }    # in GB
free_disk(){ df -k --output=avail "$HOME" | awk 'END {print int($1 / 1048576)}'; }   # in GB
other_bridge(){ ip link show br0 >/dev/null 2>&1 && [[ "$(ip -4 addr show br0)" != *"inet 10.77.0.1/24 "* ]]; }
small_pool(){ [ -f $W/pool.raw ] && [ $(stat -c %s $W/pool.raw) -lt $(numfmt --from=iec $POOL) ]; }
servers_run(){ pgrep -f '^([^ ]*/)?qemu-system-x86_64 -name (ctl-0|worker-0|worker-1) ' >/dev/null; }

# check_host: MEMORY is how many GB of it have to be free. It says everything that is wrong at once, and then the script stops.
check_host(){
  local wrong=0
  wrong(){ step "THIS HOST ISN'T READY: $*"; wrong=1; }
  [ "$(uname -m)" = x86_64 ] || wrong "it needs an x86-64 processor"
  command -v apt-get >/dev/null || wrong "it needs Ubuntu, because the scripts install packages with apt-get"
  has_kvm || wrong "it needs /dev/kvm and nested virtualization, to run virtual servers that run machines themselves"
  sudo -n true 2>/dev/null || wrong "it needs sudo without a password"
  ! other_bridge || wrong "it has a network bridge br0 that isn't the cluster's. If nothing uses it: sudo ip link delete br0"
  if [ -f $W/ctl-0.qcow2 ]; then   # a cluster is there already
    ! small_pool || wrong "the cluster in $W has less than $POOL of shared storage. Turn its three servers off with power, then rename the folder"
    [ ! -d $W/virtax/.virtax-state ] || [ "$(cat $W/virtax/.tools 2>/dev/null)" = $VER ] ||
      wrong "the cluster in $W isn't virtax $VER. Turn its three servers off with power, then rename the folder"
  else
    [ $(free_memory) -ge $MEMORY ] || wrong "it needs $MEMORY GB of free memory, and has $(free_memory)"
    [ $(free_disk) -ge 15 ] || wrong "it needs 15 GB of free disk, and has $(free_disk)"
    ! servers_run || wrong "the servers of another cluster still run. Turn each off with: CLUSTER_DIR=<its folder> $P off <server>"
  fi
  [ $wrong = 0 ] || { step "stopped before changing anything"; exit 1; }
}
