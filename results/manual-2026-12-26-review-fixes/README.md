# The other five fixes from the review of #3, on the test cluster, 26 December 2026

The fixes of #5 on real virtax 0.1.21, with real power cuts and cut networks. `new-*` is #5 and `old-*` is #4, which still has these bugs. These are **not** Resurgo's final results: Quorum did not run them, and strict mode used a stand-in for Jason's proxy.

| Bug | Before (#4) | With the fix (#5) |
|---|---|---|
| Points of a deleted machine with the same name | The new machine got the deleted one's memory. `old-five_deleted-190605` | Refused, and the 3 points are reported. With `--point` it works. `new-five_deleted-185756` |
| A typo in `--point` | All 3 good points were gone. `old-five_typo-190922` | All 3 are still there. `new-five_typo-185955` |
| Strict mode with a shared name | 488 and 288 writes confirmed without any snapshot of that machine, and no alert that names this. `old-patient-five_strict_name-*` | None confirmed, and an alert. Replies go out again once one machine is left. `new-patient-five_strict_name-*` |
| Power control that fails, four machines on one worker | They gave up after 122 s. `old-five_power-191239` | They gave up together after 30 s. `new-five_power-190213` |
| `dead_after` was fixed at 15 s | Not compared | A restore by hand takes 35 s with `30s`, and 20 s with `15s`. `new-five_dead_after-190428` |

## The earlier tests, again with #5

97 of 98 checks passed.

| Test | Checks passed | Run |
|---|---|---|
| Lifeline killed at every step | 42 of 42 | `new-kill-192730` |
| Two power cuts with two machines | 19 of 20, see below | `new-cut-193452` |
| The four fixes of #4 | 16 of 16 | `new-fix_*` |
| Broken power control | 5 of 5 | `new-broken-193724` |
| Restore by hand | 4 of 4 | `new-byhand-194012` |
| Network blips, restart of ctl-0 | 3 of 3 | `new-calm-194149` |
| Strict mode, two power cuts | 8 of 8, 0 of 868 confirmed writes lost | `new-strict-194419` |

## One failed name lookup, cause unknown

In `new-cut-193452`, both recoveries after the second cut were done, and shop-0 answered on its port with its memory. About 2 s after that, one lookup of the internal name `shop-0` from another machine failed with `Try again`, a temporary failure of the name service. The test looks only once and then stops, so shop-1 was not checked after that cut.

`names-195654` then looked up names all the time during six more power cuts, 12 recoveries:

- After a recovery was done, no lookup failed.
- Twice, a name did not exist for less than 1 s while Lifeline replaced the old copy. That is expected: at that moment no machine has the name. It is another error, `Name does not resolve`.
- The name of a machine that Lifeline does not touch never failed.

So the first failure did not come back, and we do not know what caused it.

## What this does not show

- That a stuck power control of one worker does not hold up recoveries from another. That needs three workers. The unit tests cover it.
- A cluster with virtax's default `dead_after` of 30 s. This one uses 15 s.

## The first strict mode runs were too weak

In `new-five_strict_name-185859` and `old-five_strict_name-190712`, the clients gave up after 5 s, just before the old Lifeline released their replies. So those runs show no wrongly confirmed write. In the `patient` runs they wait 60 s.

`tests/` has `tests.py`, already with the patient clients, and `names.py`. Both need the other files from the [first tests](../manual-2026-12-26-lifeline/tests/).
