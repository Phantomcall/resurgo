# How the test talks. Everything it says is also in its log.
now(){ date +%s.%N; }; say(){ echo "[$(date +%T.%3N)] $*" | tee -a $OUT/log; }
FAILED=0; fail(){ say "FAILED: $*"; FAILED=1; }   # the test goes on, so that the log shows everything
