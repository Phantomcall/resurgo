# Check 2: the new copy has the memory of the old one. The app makes "boot" up when it starts, so a fresh start has another.
B=$(last_before $OUT/probe $C)
if [ -z "$A" ]; then fail "without an answer, nothing shows whether the memory survived"
elif [ -n "$(field "$B" boot)" ] && [ "$(field "$A" boot)" = "$(field "$B" boot)" ]; then
  say "same memory: boot is still $(field "$B" boot). The counter went from $(field "$B" counter) back to $(field "$A" counter)"
else fail "the memory is gone. Before the cut: ${B:-no answer}. After it: $A"; fi
