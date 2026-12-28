# What virtax says about the two workers: alive or dead.
health(){ vx node list --json | jq -r '[.members[]|select(.kind=="worker").health]|unique|join(",")'; }     # of both in one word, if they agree
health_of(){ vx node list --json | jq -r --arg name $1 '.members[]|select(.name==$name).health'; }          # <worker>
