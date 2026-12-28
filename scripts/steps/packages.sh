# Installs the programs that run virtual servers.
step "packages"
export DEBIAN_FRONTEND=noninteractive
if ! command -v qemu-system-x86_64 >/dev/null || ! command -v cloud-localds >/dev/null; then
  sudo apt-get update -q >/dev/null
  sudo apt-get install -y -q --no-install-recommends qemu-system-x86 qemu-utils cloud-image-utils >/dev/null
fi
