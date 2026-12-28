# Waits for the servers. The steps that start or restart them load this.
NAME=([10]=ctl-0 [20]=worker-0 [21]=worker-1)
ready(){      # <address>
  local code
  while :; do
    code=0; $S ubuntu@$1 'sudo cloud-init status --wait >/dev/null; uname -r; cloud-init status' 2>/dev/null || code=$?
    [ $code = 255 ] || return $code      # 255: no connection yet, or it dropped
    sleep 1
  done
}
export -f ready; export S

# all_ready <seconds>: waits for all three at once. If one of them isn't ready in time, it says which, and the script stops.
all_ready(){
  local a code pids=() late=0
  for a in 10 20 21; do timeout $1 bash -c "ready 10.77.0.$a" & pids[a]=$!; done
  for a in 10 20 21; do
    code=0; wait ${pids[a]} || code=$?
    case $code in
    0) ;;
    124) late=1; step "NOT READY: ${NAME[a]} did not finish starting in $1 seconds. Look at: sudo tail $W/${NAME[a]}.console";;
    *) late=1; step "NOT READY: ${NAME[a]} started with errors (code $code). Look at: $S ubuntu@10.77.0.$a cloud-init status --long";;
    esac
  done
  [ $late = 0 ] || { step "stopped, because the next steps need all three servers"; exit 1; }
}
