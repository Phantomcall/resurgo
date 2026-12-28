# The build after the reviews of #33, 28 December 2026

The scripts of [`scripts/`](../../scripts/README.md) on `quorum-lab`, a boxd machine with 8 CPUs and 32 GB, with virtax 0.1.23 and the shared storage of 2 TiB. These are **not** Resurgo's final results: Quorum did not run them. Lifeline did not either: `3-gate1.sh` restores by itself. All times are in UTC.

## Three builds

| Build | What was there | Result | Time |
|---|---|---|---|
| `build-1-failed.txt` | Nothing | `STOPPED`: the test counted more machines than virtax | 6 min 17 s |
| `build-2-again.txt` | The cluster of build 1 | `BUILT` | 1 min 25 s |
| `build-3.txt` | Nothing | `BUILT` | 6 min 22 s |

**Build 1 failed because of our check, not because of virtax.** It counted `virtax-vmm` processes, and virtax keeps two empty ones ready on each worker. The check now asks the worker's kernel, which lists each virtual machine that really runs. On this cluster, it passed as it was, and failed while an empty virtual machine that virtax didn't know of ran on worker-0.

## Power cuts

| Test | virtax said worker-0 was dead after | Answered again after | Memory | Copies at the end |
|---|---|---|---|---|
| `104749`, in build 1 | 11.8 s | 14.7 s | Kept | One, but the check above failed |
| `105446`, in build 2 | 6.5 s | 8.8 s | Kept | One, on worker-1 |
| `110127`, in build 3 | 10.3 s | 13.6 s | Kept | One, on worker-1 |
| `110413`, alone | 14.6 s | 17.1 s | Kept | One, on worker-1 |
| `111016`, with `run.sh` | 11.3 s | 13.8 s | Kept | One, on worker-1 |

## Stopped on purpose

- **Ctrl-C one second after a power cut** (`stopped.txt`, `110901`): the test's log ends with `GATE 1 FAILED`, the build's with `STOPPED`, and nothing was left running. worker-0 stayed off.
- **The next test, 3 seconds later**, first blamed virtax: 71 of 100 false alarms (`110643`). virtax needs about 10 seconds to notice that a worker is off. The test now asks `power` first, and says at once: `worker-0 is off. Turn it on with: …` (`after-the-stop.txt`).

## Which scripts

Build 1 ran `854d74a`. Builds 2 and 3 and `110413` ran `837cf0c`. The stopped build, the test after it and `111016` ran the commit that adds this folder. The packages were on the host already, so installing them on a new one is still not tried.
