# expect <passes|fails> <words it has to say> <what is tried> <command>
expect(){
  local want=$1 words=$2 what=$3 got=passes out; shift 3
  out=$("$@" 2>&1); [ $? = 0 ] || got=fails      # with "|| got=fails" on the first command, bash would ignore set -e inside it
  if [ $got = $want ] && [[ $out == *"$words"* ]]; then echo "ok    $what"
  else echo "WRONG $what: it $got, and said:"; echo "$out" | sed 's/^/      /'; bad=1; fi
}
