# What the scripts share. Each one sets SCRIPTS, the folder they are in, and then loads this.
W=$HOME/cluster          # everything the scripts make is in here
P=$SCRIPTS/power
VER=0.1.23               # of virtax
POOL=2T                  # the size of the shared storage
S="ssh -i $W/id -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -o LogLevel=ERROR -o ConnectTimeout=3"
step(){ echo "[$(date +%T)] $*"; }
