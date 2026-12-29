# Stops the build while part $1 runs, with signal $2, sent to "all" of it as Ctrl-C does, or only to "build.sh".
# $4 is one more thing that the part starts. It waits like the real ones: with a helper in the background, and with one that Ctrl-C doesn't reach.
stop_build(){ (
  d=$(mktemp -d -p "$DIR"); cp -r "$SCRIPTS/build.sh" "$SCRIPTS/lib" "$SCRIPTS/gate1" $d; mkdir $d/home; echo 'check_host(){ :; }' > $d/lib/host.sh
  for part in 1-servers.sh 2-virtax.sh 3-gate1.sh; do printf '#!/bin/bash\n' > $d/$part; chmod +x $d/$part; done
  cat >> $d/$1 <<P
SCRIPTS=$d OUT=$d; . $d/gate1/say.sh; [ $1 != 3-gate1.sh ] || . $d/gate1/end.sh
sleep 8.7 & timeout 9 sleep 8.7 & ${4-}
say "it runs"; timeout 9 sleep 8.7; say "went on"
P
  HOME=$d/home setsid env --default-signal=INT $d/build.sh > $d/out 2>&1 & build=$!
  for i in $(seq 50); do grep -qs "it runs" $d/out && break; sleep 0.1; done; sleep 0.1
  started=$(pgrep -s $(pgrep -of "$d/$1") | paste -sd,)
  if [ $3 = all ]; then kill -$2 -- -$build; else kill -$2 $build; fi
  code=0; SECONDS=0; wait $build || code=$?; [ $SECONDS -le 4 ] && speed="in time" || speed="too slow"; cat $d/out
  [ $1 != 3-gate1.sh ] || echo "test log: $(tail -1 $d/log)"
  echo "The log ends with: $(tail -1 $d/home/cluster/build-*.log | grep -oE '(STOPPED|BUILT).*\.sh|went on|it runs'). Left of $(tr , '\n' <<< "$started" | wc -l): $(ps -o pid= -p "$started" | wc -l), $speed"; exit $code
) }
expect fails  "STOPPED in 1-servers.sh. Left of 6: 0, in time"  "Ctrl-C" stop_build 1-servers.sh INT all
expect fails  "STOPPED in 1-servers.sh. Left of 6: 0, in time"  "a lost connection" stop_build 1-servers.sh HUP all
expect fails  "STOPPED in 1-servers.sh. Left of 6: 0, in time"  "somebody kills only build.sh" stop_build 1-servers.sh TERM build.sh
expect fails  "STOPPED in 3-gate1.sh. Left of 6: 0, in time"    "Ctrl-C during the test" stop_build 3-gate1.sh INT all
expect fails  "GATE 1 FAILED"                          "then the test's own log says so too" stop_build 3-gate1.sh INT all
# It goes on until build.sh has said so. With a fixed time, this failed on a busy computer.
expect fails  "Waiting for: bash"                      "something that takes a moment to stop" stop_build 1-servers.sh TERM build.sh \
  "OUT=\$OUT bash -c 'trap \"\" TERM; for i in {1..200}; do grep -qs Waiting \$OUT/out && break; sleep 0.1; done' &"
