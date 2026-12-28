# Downloads the tools of virtax in version VER, and installs virtax on the servers.
R=https://storage.googleapis.com/virtax-releases
if [ "$(cat .tools 2>/dev/null)" != $VER ]; then  # without VIRTAX_VERSION, both would be the latest release
  curl -fsSL $R/install-virtax-install.sh | VIRTAX_VERSION=$VER sh
  curl -fsSL $R/install-vx.sh | VIRTAX_VERSION=$VER sh
  echo $VER > .tools
fi
step "dry run"; ./virtax-install up cluster.toml --dry-run
step "install"; ./virtax-install up cluster.toml
export VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
~/.local/bin/vx node list
