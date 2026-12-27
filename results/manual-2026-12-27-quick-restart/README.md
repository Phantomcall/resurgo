# A worker that restarts before virtax notices, on the test cluster, 27 December 2026

Patrick asked in the review of #8 what happens when a worker loses power and is on again at once. Each `power` run did `power off worker-0`, waited 1 s, and did `power on worker-0`. Lifeline was the version on `main` (with #5, without #8), taking a snapshot every 5 s. These are **not** Resurgo's final results: Quorum did not run them.

**With virtax's default `dead_after` of 30 s, the memory can be lost without a recovery or an alert. With our 15 s, that did not happen in four runs.**

| `dead_after` | Run | Virtax called worker-0 dead after | Memory | Service answered again after |
|---|---|---|---|---|
| 15 s | `first-230159`, power 1 | 13.2 s | kept | 17.8 s |
| 15 s | `dead_after-15-230900`, power 1 | 6.0 s | kept | 9.8 s |
| 15 s | `dead_after-15-230900`, power 3 | 5.8 s | kept | 10.6 s |
| 15 s | `dead_after-15-230900`, power 4 | 13.2 s | kept | 18.1 s |
| 30 s | `dead_after-30-231639`, power 1 | **never** | **lost** | 43.0 s |
| 30 s | `dead_after-30-231639`, power 3 | 22.9 s | kept | 27.5 s |

In the run that lost it, the machine started again with a new boot id and its counter at 0. Within 40.1 s of the power cut, new snapshots had pushed out all three good points. Lifeline only wrote that it had skipped six snapshots.

## Why

Worker-0 took 24 s from power on until virtax called it alive again (measured once, on the idle cluster). Virtax noticed the cut within 5.8 to 13.2 s with `dead_after = 15`, but it takes longer with 30. So it is a race between the two, and a server that boots faster than ours could win it with 15 s as well.

## What virtax shows of such a restart

Nothing. The machine's boot id does show it, and Lifeline now [reads it after every snapshot](../manual-2026-12-27-restart-fix/README.md). In the run that lost the memory, there was no `machine-phase` and no `node-health` event. The machine stayed `running` and the worker `alive` all the time. An 8 s network failure (the `network` runs) looked the same with 30 s, and there the memory was kept.

## Notes

- In `first-230159`, `FAIL ... a good point is left` is a mistake in the test: after a recovery that worked, new points replace the old ones. The run then stopped because the test had not switched worker-0 on again.
- The cluster is back on `dead_after = 15`.

`tests/quick.py` needs the other files from the [first tests](../manual-2026-12-26-lifeline/tests/) and `tests.py` from the [review fixes](../manual-2026-12-26-review-fixes/tests/).
