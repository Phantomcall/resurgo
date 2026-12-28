# Makes a network for the machine, and finds the range of public ports.
RANGE=$(vx range list --json | jq -r '.ranges[]|select(.use=="ports").name' | head -1)
NET=$(vx network create --name net-$T --json | jq -r .id)
