# Check 3, from outside: virtax's list shows what virtax believes, so this asks the workers themselves.
# Each running machine has one virtax-vmm process. A second copy that virtax doesn't know of would be one too many.
processes(){ $S ubuntu@$1 'pgrep -xc virtax-vmm || [ $? = 1 ]'; }      # pgrep ends with 1 when it finds none
listed(){ jq --arg on $1 '[.machines[]|select((.on // .worker) == $on and (.phase == "running" or .phase == "paused"))]|length' $OUT/machines.json; }
for w in worker-0:10.77.0.20 worker-1:10.77.0.21; do
  n=$(processes ${w#*:}) || n="an unknown number of"; l=$(listed ${w%:*})
  if [ "$n" = "$l" ]; then say "${w%:*} itself runs $n, as virtax says"; else fail "${w%:*} itself runs $n machines, but virtax says $l"; fi
done
