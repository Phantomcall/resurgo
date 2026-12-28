# Says how the test ended. It ends without an error only if every check passed.
[ $FAILED = 0 ] || { say "GATE 1 FAILED. Everything is in $OUT"; exit 1; }
say "GATE 1 PASSED: it answers again, with the same memory, and there is one copy"
