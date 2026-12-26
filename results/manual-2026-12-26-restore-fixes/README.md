# The four fixes from the review of #3, on the test cluster, 26 December 2026

Each bug was acted out on real virtax 0.1.21, with real power cuts and cut networks: with Lifeline as it was on `main` (`old-*`) and with the fix (`new-*`). These are **not** Resurgo's final results: Quorum did not run them, and strict mode used a stand-in for Jason's proxy.

| Bug | Old Lifeline | Fixed Lifeline |
|---|---|---|
| 1. Restore after the label was removed | Two copies ran. `old-fix_label-172308` | One copy, with its memory and port. `new-fix_label-171551` |
| 2. Restore after a forced stop and a removal | A second copy started while worker-0 was still on. `old-fix_forced_stop-175605` | Refused until worker-0 was off, then one copy, also after worker-0 was back. `new-fix_forced_stop-175307` |
| 3. New state folder repeats recovery ids | shop-1 was gone, and its port led to shop-0. `old-fix_ids-175952` | Both ran, each behind its own port. `new-fix_ids-175727` |
| 4. Lifeline restarts while fencing, and the worker is healthy again | Its power was cut. `old-fix_healthy-172623` | Its power stayed on, and it was protected again. `new-fix_healthy-171912` |

## A forced stop does not look as we thought

`stop_on_paper-174907` shows what virtax says when the worker is cut off:

- After `vx machine stop --force`, the machine stays `running` on its worker for at least 45 s. In that state, even the old Lifeline refused to restore (`old-fix_forced_stop-172428`).
- `vx machine remove` works at once, although the machine may still run. A restore after that is what made the second copy.

## The earlier tests, again with the fix

| Test | Checks passed | Run |
|---|---|---|
| Lifeline killed at every step | 42 of 42 | `new-kill-180222` |
| Two power cuts with two machines | 28 of 28 | `new-cut-180810` |
| Broken power control | 5 of 5 | `new-broken-181102` |
| Restore by hand | 4 of 4 | `new-byhand-181315` |
| Network blips, restart of ctl-0 | 3 of 3 | `new-calm-181412` |
| Strict mode, two power cuts | 8 of 8, 0 of 824 confirmed writes lost | `new-strict-181634` |

In `new-cut-180810`, services answered again after 15.1 to 21.3 s, against 13.0 and 13.2 s in the [first tests](../manual-2026-12-26-lifeline/README.md). Lifeline was not slower: from suspicion to done it took 4.8 to 5.4 s, against 5.6 and 5.7 s. virtax noticed the dead worker later, 10 to 15 s after the cut instead of 8 s.

`scripts/power` from #2 was used throughout. `status`, `off` and `on` were right for every server, and it said `unknown` when it could not find the cluster.

## Runs that failed because of the test

- `new-fix_forced_stop-171724` and `old-fix_forced_stop-172428` only stopped the machine and did not remove it, see above.
- `new-fix_ids-172032` asked a port once, 1 s after the recovery. It answered 0.2 s later, from the right machine.
- Seven runs are left out. They never started, because the old Lifeline had left worker-0 powered off.

`tests/tests.py` needs the other files from the [first tests](../manual-2026-12-26-lifeline/tests/).
