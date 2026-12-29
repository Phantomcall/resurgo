# Cutting a worker off and connecting it again. The network card is a file, and $1 is what is wrong with it.
link(){ (
  export trouble=$1 nic=$(mktemp -u -p "$DIR"); shift; [ "$trouble" = missing ] || echo "BROADCAST,MULTICAST,UP,LOWER_UP" > $nic
  sudo(){ "$@"; }
  ip(){ case "$*" in
    "link show dev tap20") [ -e $nic ] && echo "7: tap20: <$(cat $nic)> mtu 1500 master br0";;
    "link set dev tap20 down") [ "$trouble" = stuck ] || echo "BROADCAST,MULTICAST" > $nic;;
    "link set dev tap20 up") echo "NO-CARRIER,BROADCAST,MULTICAST,UP" > $nic;;
    *) echo "nobody expected: ip $*"; return 1;;
  esac; }; export -f sudo ip
  for what in "$@"; do "$SCRIPTS/link" $what ${worker:-worker-0} || exit; done | xargs
  exit ${PIPESTATUS[0]}
) }
expect passes "up down down up up"      "a link that is cut and connected again" link none status down status up status
expect fails  "is up, and not down"     "a link that can't be cut" link stuck down
expect passes "unknown"                 "a link that isn't there is not called up or down" link missing status
expect fails  "unknown worker ctl-0"    "the control server can't be cut off" eval 'worker=ctl-0 link none down'
