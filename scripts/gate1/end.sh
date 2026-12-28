# However the test ends, its last line says GATE 1 PASSED or GATE 1 FAILED, and the probe stops.
finish(){
  local code=$?
  [ -z "${PROBE-}" ] || kill $PROBE 2>/dev/null || true
  [ $code = 0 ] || say "GATE 1 FAILED. Everything is in $OUT"
}
trap finish EXIT; trap 'exit 130' INT TERM HUP      # stopped by hand, or by a lost connection
