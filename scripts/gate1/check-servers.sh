# Check 3, from outside: virtax's list shows what virtax believes, so this asks the workers themselves.
# Each worker's kernel has a list with one entry, such as 6180-13, for every virtual machine that runs there. A second copy that
# virtax doesn't know of is in it too. Counting virtax-vmm processes doesn't work: virtax keeps two empty ones ready.
in_kernel(){ $S ubuntu@$1 'list=$(sudo ls /sys/kernel/debug/kvm) || exit 1; grep -cE "^[0-9]+-[0-9]+$" <<< "$list" || [ $? = 1 ]'; }
listed(){ jq --arg on $1 '[.machines[]|select((.on // .worker) == $on and (.phase == "running" or .phase == "paused"))]|length' $OUT/machines.json; }

# A machine that is just starting or stopping is in only one of the two, so they get some seconds to agree.
end=$((SECONDS + ${AGREE_LIMIT:-15}))
while :; do
  vx machine list --json > $OUT/machines.json; same= differ=
  for w in worker-0:10.77.0.20 worker-1:10.77.0.21; do
    n=$(in_kernel ${w#*:}) || n="an unknown number of"; l=$(listed ${w%:*})
    if [ "$n" = "$l" ]; then same+="${w%:*} itself runs $n, as virtax says. "; else differ+="${w%:*} itself runs $n machines, but virtax says $l. "; fi
  done
  [ -n "$differ" ] && [ $SECONDS -lt $end ] || break
  say "${differ}Asking again"; sleep 1
done
if [ -z "$differ" ]; then say "$same"; else fail "$differ"; fi
