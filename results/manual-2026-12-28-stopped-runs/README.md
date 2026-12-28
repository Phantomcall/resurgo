# Runs stopped in the middle of a recovery, 28 December 2026

A run can be stopped by hand, or Quorum can be killed. Does anything stay behind in the cluster then? We stopped three real runs at the worst moment: virtax had just begun to make the new copy. This was on `quorum-lab`, with virtax 0.1.23. All times are in UTC.

**These are not results of Resurgo.** They have no verdict, because nobody watched them to the end. Lifeline finished its recovery in both runs that it was left alone with.

| Run | How it was stopped | Who removed everything | Left behind |
|---|---|---|---|
| `r-20261228-181126` | Ctrl-C | Quorum itself | Nothing |
| `r-20261228-181341` | Killed with `kill -9` | `quorum clean`, **with our help** | Nothing |
| `r-20261228-184817` | Killed with `kill -9` | `quorum clean` alone | Nothing |

"Nothing" means that virtax had the same machines, disks, snapshots, networks and ports as before the run, right after and a minute later. The kernels of both workers ran as many machines as before.

**The second run showed a mistake of ours.** Lifeline works on when Quorum is killed, and `quorum clean` refused to do anything while it did. We had to stop that Lifeline by hand. Now `quorum clean` stops it, and the third run is the proof. It took 17 seconds.

| File | What it has |
|---|---|
| `ctrl-c.txt`, `killed.txt` | What happened in the first two, made with `stop.sh` |
| `killed-then-clean.txt` | What happened in the third, made with `stop-then-clean.sh` |
| `r-…/` | What Quorum had saved until then. `broke-off.txt` says why there is no verdict. The second run has none, because `quorum clean` didn't write it yet. |
