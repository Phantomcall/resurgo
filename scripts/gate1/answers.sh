# Finds answers in what the probe wrote down. Each line has the time of a question, and its answer or "none".
last_before(){ awk -v t=$2 '$1 < t && /"counter"/ {l = $0} END {print l}' $1; }    # <probe file> <time>
first_after(){ awk -v t=$2 '$1 > t && /"counter"/ {print; exit}' $1; }             # <probe file> <time>
field(){ jq -r ".$2 // empty" <<< "${1#* }"; }                                     # <line> <field of the answer>
