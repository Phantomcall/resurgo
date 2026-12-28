# Gate 4: ten power cuts in strict mode with the real proxy, 27 December 2026

**Passed: 0 of 2,803 confirmed writes were lost, and all 40 checks passed.**

Each time, a worker lost its power while 8 clients wrote through the strict proxy. The machine moved back and forth between the two workers.

- **Lifeline** from `main` at `69380d0`, with a snapshot every 5 s or as soon as a reply waits.
- **The proxy** of #13 at `71b0fdb`, plus [the patch from its comments](https://github.com/Phantomcall/resurgo/pull/13#issuecomment-8114911904). The patch was not in #13 yet.
- **virtax 0.1.23** with `dead_after = 15`, on a cluster built by `scripts/`.

These are **not** Resurgo's final results. Quorum did not run them, and the service was the small test service, not `crates/kv-demo`.

| Cut | Recovery done after | Writes confirmed again after | Confirmed writes so far, lost |
|---|---|---|---|
| 1 | 12.8 s | 16.6 s | 0 of 166 |
| 2 | 15.6 s | 18.8 s | 0 of 454 |
| 3 | 16.5 s | 24.1 s | 0 of 698 |
| 4 | 14.8 s | 18.1 s | 0 of 933 |
| 5 | 21.1 s | 25.3 s | 0 of 1,200 |
| 6 | 15.1 s | 17.7 s | 0 of 1,478 |
| 7 | 11.5 s | 13.3 s | 0 of 1,790 |
| 8 | 18.3 s | 20.5 s | 0 of 2,133 |
| 9 | **63.7 s** | **65.7 s** | 0 of 2,499 |
| 10 | 15.8 s | 18.2 s | 0 of 2,803 |

The median time until writes were confirmed again is 18.5 s.

## Cut 9 took 65.7 s

The disk of the rented server stopped for about 40 s. `vmstat` shows 62 to 71% of the time spent waiting for the disk, with almost nothing written. The control server and its shared storage are on that disk, so virtax gave no answers. Lifeline said "cannot see the cluster" and later "every worker looks dead. Lifeline cuts no power until one is alive again", and carried on once virtax was back.

So a run needs the server's disk wait (`wa` in `vmstat`) next to its lost CPU time (`st`) to be judged. A 30 s limit for promise 4 would have failed this run.

## The server was slow

It lost 23% of its CPU time to others on average, and 63% at worst. Strict mode confirmed 2 to 9 writes a second, with a median reply of 0.9 to 7.3 s. In earlier runs it was 8 to 11 a second and 0.7 to 1.0 s. These runs are no measure of what strict mode costs.

`strict-110959/vmstat` has one line for every 5 s. `tests/tests-proxy.py` is `tests.py` with the real proxy and clients that wait 60 s for a reply. It needs the other files from the [first tests](../manual-2026-12-26-lifeline/tests/).
