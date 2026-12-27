# Noticing a worker that restarts faster than virtax does, on the test cluster, 27 December 2026

The fix for what the [quick restart tests](../manual-2026-12-27-quick-restart/README.md) found, on real virtax 0.1.21. After every snapshot, Lifeline reads the machine's boot id. If it has changed, Lifeline raises an alert, keeps the last good snapshots and takes no new ones. These are **not** Resurgo's final results: Quorum did not run them, and strict mode used a stand-in for Jason's proxy.

**All six unnoticed restarts were caught, and `resurgo restore` brought the memory back each time.**

To make sure that virtax misses the restart, these runs used `dead_after = 60`. Each one did `power off worker-0`, waited 1 s, and did `power on worker-0`.

| Run | Noticed after the power cut | `resurgo restore` took | Confirmed writes lost |
|---|---|---|---|
| `first-restart-000628`, power 1 | 70.5 s | 66.1 s | |
| `first-restart-000628`, strict 2 | 53.7 s | 65.1 s | 0 of 78 |
| `first-restart-000628`, power 4 | 39.3 s | 63.9 s | |
| `first-restart-000628`, strict 5 | 31.2 s | 65.1 s | 0 of 78 |
| `final-restart-004447`, power 1 | 31.3 s | 64.5 s | |
| `final-restart-004447`, strict 2 | 32.8 s | 65.0 s | 0 of 86 |

- Lifeline can only notice it once the worker has booted again, which takes about 24 s.
- A restore by hand first watches the worker for `dead_after` and 2 more seconds, so 62 of the 65 s come from `dead_after = 60`.
- In strict mode, no reply went out between the restart and the restore.
- An 8 s network failure (`first-restart-000628`, network 3) caused no false alarm, and snapshots went on.

`first-*` is the fix before its last change, `final-*` the fix as it is now. The last change: a snapshot whose boot id could not be read is used last in a recovery.

## The earlier tests, again

These ran with our usual `dead_after = 15`.

| Test | `first-*` | `final-*` |
|---|---|---|
| Two power cuts with two machines | 20 of 21, see below | 28 of 28 |
| Strict mode | 8 of 8, 0 of 560 confirmed writes lost | 4 of 4, 0 of 243 lost |
| Network blips, restart of ctl-0 | 3 of 3 | not run again |
| Restore by hand | 0 of 1, see below | 4 of 4, twice |

Lifeline killed at every step, and broken power control, were not run again on the cluster. The unit tests cover both.

## The two failures

- **`first-byhand-004315`** is a mistake in the test. It asked the machine once, with a limit of about 1 s, exactly while a snapshot had the machine paused. The probe shows a pause of about 1 s, after which the counter went on with the same boot id. The test now asks again.
- **`first-cut-003002`** stopped after both recoveries of the second cut were done, because the test found no answers from shop-1 where it expected some. The probe shows that both machines already had gaps of 8 to 9 s in the 20 s before that cut, so the cluster was slow by then. The cause is not proven. The rented server was losing up to 47% of its CPU time to others that night.

## Does the fix slow Lifeline down?

No difference that these runs could show. `turns-*` is one power cut with two machines, with the version on `main` (`old`) and the fix (`new`) in turns. All six passed 14 of 14 checks.

| Turn | `old`: answers again after | `new`: answers again after |
|---|---|---|
| 1 | 17.4 and 17.8 s | 16.9 and 16.9 s |
| 2 | 12.6 and 12.9 s | 11.9 and 12.1 s |
| 3 | 15.7 and 16.0 s | 21.7 and 21.8 s |

Three turns are too few to rule out a small difference.

`tests/restart.py` needs the other files from the [first tests](../manual-2026-12-26-lifeline/tests/), and `tests.py` from the [review fixes](../manual-2026-12-26-review-fixes/tests/) saved as `tests-patient.py`.
