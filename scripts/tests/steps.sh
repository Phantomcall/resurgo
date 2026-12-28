# Single steps, with stand-ins for the servers. The commands meant for a server run here, with a sudo that does nothing.
servers_here(){   # to be used inside ( )
  set -euo pipefail
  HOME=$(mktemp -d -p "$DIR"); . "$SCRIPTS/lib/common.sh"; . "$SCRIPTS/lib/servers.sh"; P=true
  sudo(){ case "$*" in *"$BROKEN"*) echo "failed: $*" >&2; return 1;; esac; [ "$1" != tee ] || cat >/dev/null; }; export -f sudo; export BROKEN
  here(){ bash -c "${2//\/dev\/kvm/$KVM}"; }; S=here; all_ready(){ :; }
}
storage(){ ( BROKEN=$1 KVM=/dev/null; servers_here; . "$SCRIPTS/steps/storage.sh"; echo "went on" ) }
expect passes "went on"             "shared storage that starts" storage nothing
expect fails  "enable --now"        "shared storage that can't start" storage "enable --now pool-target"
expect fails  "tee"                 "shared storage whose script can't be written" storage "tee /usr/local/sbin/pool-target"

workers(){ ( BROKEN=nothing KVM=$1; servers_here; . "$SCRIPTS/steps/start.sh"; echo "went on" ) }
expect passes "went on"             "workers that can run machines" workers /dev/null
expect fails  "worker-0 has no"     "a worker that can't run machines" workers /dev/no-kvm

# Your own ssh settings: $1 is what is in them before, $2 is "full" if the disk fills up while they are copied.
ssh_settings(){ (
  BROKEN=nothing; servers_here; full=$2; mkdir ~/.ssh; [ -z "$1" ] || printf "$1" > ~/.ssh/config
  cat(){ if [ $# = 1 ] && [ "$full" = full ]; then head -c 9 "$1"; echo "No space left" >&2; return 1; else command cat "$@"; fi; }
  trap 'echo "settings: $(tr "\n" "," < ~/.ssh/config)"' EXIT
  . "$SCRIPTS/steps/ssh-config.sh"; . "$SCRIPTS/steps/ssh-config.sh"
) }
expect passes "settings: Include config.resurgo,Host a,Host b,"  "ssh settings are kept, also the second time" ssh_settings 'Host a\nHost b\n' ''
expect passes "settings: Include config.resurgo,"                "there were no ssh settings" ssh_settings '' ''
expect fails  "settings: Host a,Host b,"                         "ssh settings are kept when the disk is full" ssh_settings 'Host a\nHost b\n' full

startable(){ local f bad=0; for f in $(find "$SCRIPTS" -type f -perm -u+x); do [ "$(head -c 2 "$f")" = '#!' ] || { echo "no first line: $f"; bad=1; }; done; return $bad; }
expect passes ""                    "a program can start every script that is made to be started" startable

# The test's own helper: a script that breaks halfway has to count as failing.
breaks(){ ( set -e; echo "started"; false; echo "went on" ) }
expect fails  "started"             "a script that breaks halfway counts as failing" breaks
