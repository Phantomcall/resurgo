#!/usr/bin/env bash
# try-demo.sh <address> <command that kills the service> <command that starts it again>
# Checks that the demo service keeps what it confirmed, stores a repeat once, and loses its counter.
set -euo pipefail
at=$1 kill=$2 start=$3
fail(){ echo "FAILED: $*" >&2; exit 1; }
ask(){ curl -fsS --max-time 5 "$@"; }
up(){ for _ in $(seq 50); do ask "$at/health" >/dev/null 2>&1 && return; sleep 0.2; done; fail "no answer from $at/health"; }
write(){ ask -H 'content-type: application/json' -d "{\"client\":\"try\",\"seq\":$1,\"value\":\"$2\"}" "$at/write" | jq .index; }

up
first=$(write 1 one); second=$(write 2 two)
[ "$second" = $((first + 1)) ] || fail "the second write got index $second after $first"
sleep 2; before=$(ask "$at/memory" | jq .counter)
[ "$before" -ge 10 ] || fail "the counter is only at $before after 2 seconds"

$kill >/dev/null; $start >/dev/null; up
after=$(ask "$at/memory" | jq .counter)
[ "$after" -lt "$before" ] || fail "the counter went from $before to $after, so nothing restarted"
[ "$(write 2 two)" = "$second" ] || fail "a repeat was stored again"
values=$(ask "$at/log?from=$first" | jq -r '[.[] | select(.client == "try") | .value] | join(" ")')
[ "$values" = "one two" ] || fail "after the crash, the log has: $values"
echo "The demo service works: 2 writes kept, 1 repeat ignored, counter $before before the crash and $after after it."
