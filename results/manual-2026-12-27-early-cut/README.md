# A power cut while there is only the first snapshot, 27 December 2026

The problem from the review of #23, on real virtax 0.1.23 with `dead_after = 15`. Worker-0 loses its power as soon as Lifeline has saved the boot id of the machine's first snapshot. These are **not** Resurgo's final results: Quorum did not run them.

| Version | Memory back | False "memory lost" alert | Runs |
|---|---|---|---|
| #23 at `22fcad8`, without the fix | 4 of 4 | **4 of 4** | `without-fix-195115`, `without-fix-200341` |
| With the fix | 3 of 3 | 0 of 3 | `with-fix-195204` |

So Linux creates the id when Lifeline first reads it, also in a real virtax machine: nothing else had read it before. The fix reads it once before the first snapshot.

The first round of `without-fix-195115` ended while it was being set up, because an earlier test was still cleaning up. It shows nothing and is not counted.

## The rest of #23 with the fix

Built from this branch merged into `main`, with the proxy of #13 at `71b0fdb` and [the patch from its comments](https://github.com/Phantomcall/resurgo/pull/13#issuecomment-8114911904).

**Four power cuts in strict mode, 16 of 16 checks passed** (`with-fix-strict-195829`). 8 clients wrote through the proxy.

| Cut | Writes confirmed again after | Confirmed writes so far, lost |
|---|---|---|
| 1 | 15.4 s | 0 of 206 |
| 2 | 17.4 s | 0 of 660 |
| 3 | 11.8 s | 0 of 1,076 |
| 4 | 15.1 s | 0 of 1,440 |

The host lost 2.5% of its CPU time to others on average, and 11% at worst (`vmstat`, one line for every 5 s). The service was the small test service, not `crates/kv-demo`.

**The second worker restarts during the recovery** (`with-fix-second-195517`): noticed, 3 of 3 good points left, and `resurgo restore` brought the memory back.

`tests/early.py` needs the other files from the [first tests](../manual-2026-12-26-lifeline/tests/) and `tests.py` from [gate 4](../manual-2026-12-27-gate-4/tests/tests-proxy.py).
