# Freezing virtax's worker program and letting it go on. The worker is this computer, and the program's state is a file.
pause(){ (
  export trouble=$1 state=$(mktemp -p "$DIR"); shift; echo Ssl > $state
  ssh(){ [ "$trouble" = unreachable ] && { echo "ssh: No route to host" >&2; return 255; }; bash -c "${@: -1}"; }
  systemctl(){ [ "$trouble" = stopped ] && echo 0 || echo 4711; }
  ps(){ [ "$*" = "-o stat= -p 4711" ] && [ "$trouble" != gone ] && cat $state; }
  sudo(){ case "$*" in
    "-n kill -STOP 4711") [ "$trouble" = stuck ] || echo Tsl > $state;;
    "-n kill -CONT 4711") echo Ssl > $state;;
    *) echo "nobody expected: sudo $*"; return 1;;
  esac; }; export -f ssh systemctl ps sudo
  for what in "$@"; do "$SCRIPTS/pause" $what ${worker:-worker-0} || exit; done | xargs
  exit ${PIPESTATUS[0]}
) }
expect passes "off on on off off"       "a program that is frozen and goes on again" pause none status on status off status
expect fails  "is off, and not on"      "a program that can't be frozen" pause stuck on
expect passes "unknown"                 "a program that doesn't run is not called frozen or fine" pause stopped status
expect fails  "of worker-0 is unknown" "and nothing is sent to it"              pause stopped on
expect passes "unknown"                 "neither is one that ended just now"     pause gone status
expect passes "unknown"                 "neither is one on a worker that can't be reached" pause unreachable status
expect fails  "is unknown, and not off" "a worker that can't be reached still has to be let go on" pause unreachable off
expect fails  "unknown worker ctl-0"    "the control server can't be paused" eval 'worker=ctl-0 pause none on'
