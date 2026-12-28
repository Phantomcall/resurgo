# Check 3: there is exactly one copy, and it runs on worker-1. Judges the list that check-servers.sh compared with the workers.
one_copy(){   # <list of machines> <name>
  jq -e --arg name "$2" '[.machines[] | select(.name == $name)] | length == 1 and .[0].phase == "running" and (.[0].on // .[0].worker) == "worker-1"' <<< "$1" >/dev/null
}
vx machine list | tee -a $OUT/log; say "now: $(tail -1 $OUT/probe)"
if one_copy "$(cat $OUT/machines.json)" shop-$T; then say "one copy: shop-$T runs on worker-1 and nowhere else"
else fail "there isn't exactly one running copy of shop-$T on worker-1. See $OUT/machines.json"; fi
