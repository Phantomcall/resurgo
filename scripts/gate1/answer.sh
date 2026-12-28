# Waits for the first answer after the cut.
for i in $(seq 100); do L=$(tail -1 $OUT/probe); [[ $L == *counter* ]] && awk -v c=$C -v t=${L%% *} 'BEGIN{exit !(t>c+1)}' && break; sleep 0.2; done
say "ANSWERS AGAIN after $(echo "${L%% *}-$C" | bc)s: $L"
