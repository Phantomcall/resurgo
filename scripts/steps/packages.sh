# Installs the programs that run virtual servers, and jq and bc, which the test needs.
step "packages"
# apt-get gives up at once while Ubuntu updates itself, as it does on a fresh host. This waits for that, 5 minutes at most.
packages(){      # <what apt-get should do>
  local i err; err=$(mktemp)
  for i in $(seq 60); do
    if sudo env DEBIAN_FRONTEND=noninteractive LC_ALL=C apt-get -y -q "$@" >/dev/null 2>$err; then rm $err; return 0; fi
    grep -qE 'Could not get lock|Unable to (acquire|lock)' $err || break
    [ $i != 1 ] || step "Ubuntu is updating itself. Waiting until it is done"
    sleep 5
  done
  cat $err >&2; rm $err; return 1
}
for c in qemu-system-x86_64 cloud-localds jq bc; do
  command -v $c >/dev/null && continue
  packages update
  packages install --no-install-recommends qemu-system-x86 qemu-utils cloud-image-utils jq bc
  break
done
