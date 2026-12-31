# Turning a server on. The program that runs it only says what it was asked for. $1 is the server, $2 "small" or nothing.
power_on(){ (
  export CLUSTER_DIR=$(mktemp -d -p "$DIR"); touch $CLUSTER_DIR/$1.qcow2; [ -z "$2" ] || touch $CLUSTER_DIR/$2
  sudo(){ case $1 in sh) echo looked;; qemu-system-x86_64) grep -oE -- '-smp .* -display' <<< "$*" | sed 's/ -display//' ;; esac; }
  ip(){ :; }; export -f sudo ip; "$SCRIPTS/power" on $1 | xargs
) }
expect passes "-smp 4 -m 8G on"     "a worker" power_on worker-0 ''
expect passes "-smp 2 -m 4608M on"  "a worker of a small cluster" power_on worker-1 small
expect passes "-smp 2 -m 4G on"     "the control server" power_on ctl-0 ''
expect passes "-smp 2 -m 3G on"     "the control server of a small cluster" power_on ctl-0 small
