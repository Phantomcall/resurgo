# The test passes only if every check did. If not, end.sh has the last word.
[ $FAILED = 0 ] || exit 1
say "GATE 1 PASSED: it answers again, with the same memory, and there is one copy"
