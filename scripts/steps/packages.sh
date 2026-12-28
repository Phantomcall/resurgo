# Installs the programs that run virtual servers, and jq and bc, which the test needs.
step "packages"
export DEBIAN_FRONTEND=noninteractive
for c in qemu-system-x86_64 cloud-localds jq bc; do
  command -v $c >/dev/null && continue
  sudo apt-get update -q >/dev/null
  sudo apt-get install -y -q --no-install-recommends qemu-system-x86 qemu-utils cloud-image-utils jq bc >/dev/null
  break
done
