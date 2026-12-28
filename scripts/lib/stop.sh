# However the build ends, its last line says BUILT or STOPPED, on the screen and in LOG. build.sh loads this.
part="build.sh" pid=
exec > >(trap '' TERM HUP; exec tee -ia $LOG) 2>&1; tee=$!      # a stop must not reach tee, or the last lines are lost (-i: Ctrl-C)

# Ends all that the part started. What runs as root, such as installing packages, can't be told to stop: it gets a minute.
end_part(){
  kill $pid 2>/dev/null || true; pkill -s $pid || true
  for i in $(seq 300); do
    pgrep -s $pid >/dev/null || return 0
    [ $i != 5 ] || step "stopping. Waiting for: $(pgrep -l -s $pid | cut -d' ' -f2 | paste -sd' ')"
    sleep 0.2
  done
  step "this still runs:"; pgrep -a -s $pid; return 1
}
stopped(){
  local code=$? ended=yes; trap '' INT TERM HUP
  [ -z "$pid" ] || end_part || ended=no
  [ $code = 0 ] || step "STOPPED in $part. The lines above say why, unless you stopped it. They are also in $LOG"
  exec >&- 2>&-; [ $ended = no ] || wait $tee
}
trap stopped EXIT; trap 'exit 130' INT TERM HUP      # Ctrl-C, kill, or a lost connection
