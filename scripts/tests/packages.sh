# Installing packages, with an apt-get that does what $1 says the first two times, and works after that.
install(){ (
  set -euo pipefail; . "$SCRIPTS/lib/common.sh"; asked=$(mktemp -p "$DIR"); trouble=$1
  command(){ [ "$2" != bc ]; }; sleep(){ :; }
  sudo(){ echo >> $asked; [ $(wc -l < $asked) -le 2 ] || return 0; echo "$trouble" >&2; [ -z "$trouble" ]; }
  trap 'echo "asked $(wc -l < $asked) times"' EXIT; . "$SCRIPTS/steps/packages.sh"; echo "went on"
) }
expect passes "asked 2 times"              "a program is missing, and gets installed" install ''
expect passes "Waiting until it is done"   "Ubuntu is updating itself" install 'E: Could not get lock /var/lib/dpkg/lock-frontend. It is held by process 1 (apt)'
expect passes "asked 4 times"              "it tries again until that is done" install 'E: Unable to acquire the dpkg frontend lock (/var/lib/dpkg/lock-frontend)'
expect fails  "asked 1 times"              "another error isn't waited for" install 'E: Unable to fetch some archives'
