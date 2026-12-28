# Lets vx talk to the test cluster.
cd $HOME/cluster/virtax; export PATH=$HOME/.local/bin:$PATH
export VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat .virtax-state/api-key)"
vx(){ timeout --foreground 300 vx "$@"; }      # by itself, vx can wait forever
