# Shows which copies there are at the end.
vx machine list | tee -a $OUT/log; say "now: $(tail -1 $OUT/probe)"
