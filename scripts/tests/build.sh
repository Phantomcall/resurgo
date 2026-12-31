# The one command, with stand-ins for the three scripts it runs. $1 is the one that fails. The end shows what ran.
build(){ (
  local d; d=$(mktemp -d -p "$DIR"); cp -r "$SCRIPTS/build.sh" "$SCRIPTS/lib" $d
  echo 'check_host(){ [ '$1' != host ] || { echo "host refused"; exit 1; }; }' > $d/lib/host.sh
  for part in 1-servers.sh 2-virtax.sh 3-gate1.sh; do printf '#!/bin/bash\necho "%s ran"; [ %s != %s ]\n' $part $1 $part > $d/$part; chmod +x $d/$part; done
  mkdir $d/home; code=0; HOME=$d/home $d/build.sh ${2-} > $d/out 2>&1 || code=$?
  cat $d/out; echo "ran: $(grep -o '^[1-3].* ran' $d/out | cut -c1 | tr -d '\n'). Logged: $(cat $d/home/cluster/build-*.log 2>/dev/null | grep -c ' ran$')"; [ ! -f $d/home/cluster/small ] || echo "a small cluster"; exit $code
) }
expect passes "a small cluster"            "a small cluster is noted for the power switch" build none --small
expect fails  "use: ./build.sh"            "an option that isn't there" build none --tiny
expect passes "ran: 123. Logged: 3"        "the one command runs all three, in order, and logs them" build none
expect passes "BUILT"                      "it says so at the end" build none
expect fails  "ran: . Logged: 0"           "it runs nothing on a host that isn't ready" build host
expect fails  "ran: 1. Logged: 1"          "it stops when the servers can't be made" build 1-servers.sh
expect fails  "ran: 12. Logged: 2"         "it stops when virtax can't be installed" build 2-virtax.sh
expect fails  "STOPPED in 3-gate1.sh"      "it fails when the test fails" build 3-gate1.sh
