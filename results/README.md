# The 40 final runs, 31 December 2026

**40 of 40 runs passed. In strict mode, 0 of 24,695 confirmed writes were lost.** These are Resurgo's final results: ten runs of each kind, all made after the code freeze (20:00 in Lagos, 19:00 UTC), on `quorum-lab`, by one script without a person in between. The first write of the first run came at 19:03:23 UTC, and the last fault at 19:51:07 UTC.

Every number about a run was taken from its saved files by a program, not typed by hand. The short version is in [the README](../README.md#results).

| Fault | Runs | Passed | Back after (median) | Back after (fastest to slowest) | Confirmed work lost (median) | Confirmed work lost (least to most) | Confirmed writes | of them lost |
|---|---|---|---|---|---|---|---|---|
| Power cut | 10 | 10 | 1.3 s | 1.1 s to 1.5 s | 4.0 s | 1.9 s to 5.1 s | 8,082 | 568 |
| Network cut | 10 | 10 | 3.9 s | 3.7 s to 4.1 s | 2.3 s | 0.4 s to 5.4 s | 7,968 | 383 |
| Paused worker program | 10 | 10 | 14.3 s | 10.2 s to 17.1 s | 16.5 s | 11.3 s to 18.6 s | 9,523 | 2,368 |
| Power cut, strict mode | 10 | 10 | 1.2 s | 1.1 s to 1.4 s | none | none | 24,695 | 0 |

- **Back after**: from the fault to the first good answer of the service.
- **Confirmed work lost**: the time from the last confirmed write that survived to the fault. After a pause, the old copy can go on confirming writes, and then it is the time to the last of those. Normal mode loses what came after the last snapshot, a few seconds at most after a power or a network cut. Strict mode promises to lose nothing.
- Times are rounded up to a tenth of a second, so none looks shorter than it was.

## What stands out

- **After a power cut, the service is back in a little over a second.** Strict mode is as fast, and loses nothing. Its clients wait a little longer for their first confirmation, because the new copy first hears again what came after its snapshot.
- **A network cut takes 2.5 s longer (median), on purpose.** The worker may still be running, so Lifeline waits until it has been silent for 3 seconds before it cuts the power.
- **A paused worker program costs the most.** The server still answers, so only virtax can tell that something is wrong, and Lifeline suspected it after 7.1 s to 13.8 s. The old copy went on answering until its worker was turned off, so the service was really away for only 0.6 s to 1.0 s. But what the old copy confirmed since the restored snapshot is lost: 11.3 s to 18.6 s of work. Strict mode is there for this, but these 40 runs only tried it with power cuts. [Earlier runs](manual-2026-12-30-catch-up/README.md) tried it with a pause, and lost nothing.
- **There was never more than one copy.** The old worker was always off before the new copy was started. The shortest time between the two was 36 ms.
- **One stall, long after a recovery.** In [`r-20261231-191018`](r-20261231-191018/summary.json), the service was silent for 3.5 s, from 27 s after the fault. The recovery had been done for 11 s. A snapshot of the new copy took 4.4 s at that moment, while the test machine was waiting for its disk (see [below](#the-test-machine-during-the-runs)). The median of all 452 snapshots in these runs is 129 ms. No write that was confirmed after the recovery was lost, and none of the five promises is about such a stall, so the run passed. In the other 39 runs, the service was never silent for longer than 0.5 s after the recovery.

## The five promises

| Promise | Kept | Broken | Not checked |
|---|---|---|---|
| 1. Bounded loss | 40 | 0 | 0 |
| 2. No holes | 40 | 0 | 0 |
| 3. One copy | 40 | 0 | 0 |
| 4. Automatic return | 40 | 0 | 0 |
| 5. Strict mode | 10 | 0 | 0 |

Promise 5 only applies in strict mode. [The README](../README.md) says what each one means.

## What was tested, and how

| What | |
|---|---|
| Code | `be9f5f6e0a03`, the last commit that changed the programs, the tests or the scripts. All 40 runs name it. On `main`, it was merged with `eb3aaf2` ([#76](https://github.com/Phantomcall/resurgo/pull/76)). |
| Cluster | virtax 0.1.23 on three virtual servers: `ctl-0`, `worker-0` and `worker-1`, built by [`scripts/`](../scripts/README.md) |
| Host | `quorum-lab`, a boxd machine with 16 CPUs and 32 GB of memory. Nothing else was running on it when the runs began, and nothing was merged into `main` until they were over. |
| Service | [The demo service](../crates/kv-demo/README.md), in a machine with 512 MB of memory that keeps everything in memory only |
| Clients | Normal mode: 8. Strict mode: 24, through the strict proxy. They write all the time, and wait up to a second between two writes. |
| Snapshots | Every 5 seconds, or after 2,000 writes in strict mode. Lifeline keeps the three newest that are ready. |
| The moment of the fault | 10 to 20 s after the first write. It follows from the run's seed, which was drawn at random. |

**The three faults.** Power cut: the worker's process is killed at once, like pulling its plug. Network cut: the worker goes on, but nobody reaches it. Paused worker program: virtax's program on the worker is frozen, while the service on it may go on.

**The rules, agreed two days before.** Exactly ten runs of each kind, by turns: power, network, pause, strict. A run with a verdict is never repeated or removed, whatever it says. Only one that broke off without a verdict is made again, and it stays in the list. After three failures in a row the script stops, so that a person can look, and those runs count too. Before each run, the script waited until both workers were healthy and the cluster was empty.

**Before the freeze** we made four rehearsals of four runs each on this day, the last one from 18:54 to 18:59 UTC on the same code. All 16 passed. They don't count and aren't in this folder.

## Every run

In the order in which they were made within each kind. All times are in UTC.

### Power cut

| Run | Seed | Fault at | Fault after | Back after | Away for | First write confirmed after | Work lost | Confirmed writes | of them lost | Result | Second check |
|---|---|---|---|---|---|---|---|---|---|---|---|
| [`r-20261231-190309`](r-20261231-190309/summary.json) | 155821 | 19:03:33 | 10.8 s | 1.1 s | 1.3 s | 1.2 s | 2.7 s | 738 | 42 | passed | agrees |
| [`r-20261231-190753`](r-20261231-190753/summary.json) | 179491 | 19:08:24 | 18.3 s | 1.2 s | 1.3 s | 1.2 s | 5.0 s | 905 | 79 | passed | agrees |
| [`r-20261231-191251`](r-20261231-191251/summary.json) | 290674 | 19:13:22 | 18.1 s | 1.2 s | 1.3 s | 1.5 s | 4.6 s | 856 | 60 | passed | agrees |
| [`r-20261231-191744`](r-20261231-191744/summary.json) | 321021 | 19:18:12 | 15.8 s | 1.3 s | 1.5 s | 1.3 s | 2.1 s | 844 | 37 | passed | agrees |
| [`r-20261231-192237`](r-20261231-192237/summary.json) | 30141 | 19:23:08 | 18.4 s | 1.5 s | 1.7 s | 1.5 s | 5.0 s | 900 | 82 | passed | agrees |
| [`r-20261231-192726`](r-20261231-192726/summary.json) | 305095 | 19:27:53 | 13.6 s | 1.5 s | 1.7 s | 1.5 s | 5.1 s | 800 | 78 | passed | agrees |
| [`r-20261231-193219`](r-20261231-193219/summary.json) | 50911 | 19:32:44 | 12.5 s | 1.4 s | 1.5 s | 1.4 s | 4.0 s | 768 | 60 | passed | agrees |
| [`r-20261231-193705`](r-20261231-193705/summary.json) | 294289 | 19:37:29 | 11.3 s | 1.4 s | 1.5 s | 1.4 s | 2.9 s | 776 | 42 | passed | agrees |
| [`r-20261231-194157`](r-20261231-194157/summary.json) | 262250 | 19:42:28 | 10.4 s | 1.1 s | 1.3 s | 1.2 s | 1.9 s | 718 | 29 | passed | agrees |
| [`r-20261231-194646`](r-20261231-194646/summary.json) | 640261 | 19:47:11 | 12.2 s | 1.4 s | 1.5 s | 1.4 s | 4.0 s | 777 | 59 | passed | agrees |

### Network cut

| Run | Seed | Fault at | Fault after | Back after | Away for | First write confirmed after | Work lost | Confirmed writes | of them lost | Result | Second check |
|---|---|---|---|---|---|---|---|---|---|---|---|
| [`r-20261231-190416`](r-20261231-190416/summary.json) | 186298 | 19:04:42 | 12.5 s | 3.8 s | 3.9 s | 4.1 s | 4.3 s | 782 | 69 | passed | agrees |
| [`r-20261231-190907`](r-20261231-190907/summary.json) | 629075 | 19:09:33 | 13.6 s | 3.9 s | 4.0 s | 4.1 s | 0.4 s | 798 | 4 | passed | agrees |
| [`r-20261231-191403`](r-20261231-191403/summary.json) | 638839 | 19:14:29 | 12.5 s | 3.9 s | 3.9 s | 4.2 s | 3.9 s | 825 | 62 | passed | agrees |
| [`r-20261231-191855`](r-20261231-191855/summary.json) | 171731 | 19:19:22 | 13.7 s | 3.7 s | 3.9 s | 3.8 s | 5.4 s | 812 | 77 | passed | agrees |
| [`r-20261231-192351`](r-20261231-192351/summary.json) | 917178 | 19:24:15 | 10.8 s | 4.1 s | 4.1 s | 4.2 s | 2.4 s | 753 | 34 | passed | agrees |
| [`r-20261231-192836`](r-20261231-192836/summary.json) | 331405 | 19:29:03 | 14.2 s | 3.9 s | 4.1 s | 4.1 s | 0.9 s | 766 | 11 | passed | agrees |
| [`r-20261231-193327`](r-20261231-193327/summary.json) | 297446 | 19:33:52 | 12.5 s | 4.0 s | 4.1 s | 4.0 s | 4.0 s | 771 | 55 | passed | agrees |
| [`r-20261231-193812`](r-20261231-193812/summary.json) | 866327 | 19:38:40 | 15.2 s | 3.8 s | 3.9 s | 3.9 s | 1.7 s | 829 | 27 | passed | agrees |
| [`r-20261231-194310`](r-20261231-194310/summary.json) | 231087 | 19:43:36 | 14.0 s | 3.7 s | 3.9 s | 3.9 s | 0.5 s | 778 | 8 | passed | agrees |
| [`r-20261231-194754`](r-20261231-194754/summary.json) | 669122 | 19:48:23 | 15.6 s | 3.9 s | 4.1 s | 4.3 s | 2.2 s | 854 | 36 | passed | agrees |

### Paused worker program

| Run | Seed | Fault at | Fault after | Back after | Away for | First write confirmed after | Work lost | Confirmed writes | of them lost | Result | Second check |
|---|---|---|---|---|---|---|---|---|---|---|---|
| [`r-20261231-190527`](r-20261231-190527/summary.json) | 612854 | 19:05:56 | 15.2 s | 10.2 s | 0.8 s | 10.2 s | 11.3 s | 905 | 174 | passed | agrees |
| [`r-20261231-191018`](r-20261231-191018/summary.json) | 724720 | 19:10:43 | 11.8 s | 15.6 s | 0.7 s | 15.6 s | 18.6 s | 960 | 285 | passed | agrees |
| [`r-20261231-191514`](r-20261231-191514/summary.json) | 269256 | 19:15:37 | 10.7 s | 15.4 s | 0.6 s | 15.5 s | 16.9 s | 953 | 277 | passed | agrees |
| [`r-20261231-192007`](r-20261231-192007/summary.json) | 672946 | 19:20:33 | 13.2 s | 12.5 s | 0.8 s | 12.6 s | 11.5 s | 941 | 181 | passed | agrees |
| [`r-20261231-192500`](r-20261231-192500/summary.json) | 235901 | 19:25:28 | 14.9 s | 10.8 s | 0.6 s | 10.8 s | 11.6 s | 943 | 182 | passed | agrees |
| [`r-20261231-192948`](r-20261231-192948/summary.json) | 781270 | 19:30:11 | 10.8 s | 15.5 s | 0.9 s | 15.6 s | 16.9 s | 938 | 281 | passed | agrees |
| [`r-20261231-193437`](r-20261231-193437/summary.json) | 932653 | 19:35:02 | 12.1 s | 14.0 s | 0.7 s | 14.1 s | 17.1 s | 933 | 264 | passed | agrees |
| [`r-20261231-193925`](r-20261231-193925/summary.json) | 579515 | 19:39:53 | 14.9 s | 10.8 s | 0.9 s | 10.8 s | 11.6 s | 901 | 184 | passed | agrees |
| [`r-20261231-194421`](r-20261231-194421/summary.json) | 53484 | 19:44:45 | 10.8 s | 14.5 s | 0.8 s | 14.6 s | 16.2 s | 958 | 259 | passed | agrees |
| [`r-20261231-194908`](r-20261231-194908/summary.json) | 401446 | 19:49:41 | 19.7 s | 17.1 s | 1.0 s | 17.1 s | 17.5 s | 1,091 | 281 | passed | agrees |

### Power cut, strict mode

| Run | Seed | Fault at | Fault after | Back after | Away for | First write confirmed after | Work lost | Confirmed writes | of them lost | Result | Second check |
|---|---|---|---|---|---|---|---|---|---|---|---|
| [`r-20261231-190644`](r-20261231-190644/summary.json) | 987683 | 19:07:10 | 11.9 s | 1.2 s | 1.3 s | 1.6 s | none | 2,368 | 0 | passed | agrees |
| [`r-20261231-191140`](r-20261231-191140/summary.json) | 645724 | 19:12:06 | 13.0 s | 1.3 s | 1.3 s | 1.7 s | none | 2,449 | 0 | passed | agrees |
| [`r-20261231-191632`](r-20261231-191632/summary.json) | 520179 | 19:17:01 | 15.8 s | 1.2 s | 1.3 s | 1.5 s | none | 2,495 | 0 | passed | agrees |
| [`r-20261231-192124`](r-20261231-192124/summary.json) | 882353 | 19:21:54 | 16.7 s | 1.4 s | 1.5 s | 1.7 s | none | 2,555 | 0 | passed | agrees |
| [`r-20261231-192618`](r-20261231-192618/summary.json) | 61665 | 19:26:42 | 11.2 s | 1.2 s | 1.3 s | 1.5 s | none | 2,353 | 0 | passed | agrees |
| [`r-20261231-193105`](r-20261231-193105/summary.json) | 340091 | 19:31:35 | 16.0 s | 1.4 s | 1.5 s | 1.6 s | none | 2,499 | 0 | passed | agrees |
| [`r-20261231-193554`](r-20261231-193554/summary.json) | 769705 | 19:36:22 | 13.3 s | 1.2 s | 1.3 s | 1.7 s | none | 2,402 | 0 | passed | agrees |
| [`r-20261231-194042`](r-20261231-194042/summary.json) | 892182 | 19:41:13 | 17.0 s | 1.3 s | 1.3 s | 1.7 s | none | 2,515 | 0 | passed | agrees |
| [`r-20261231-194538`](r-20261231-194538/summary.json) | 283486 | 19:46:03 | 12.1 s | 1.1 s | 1.1 s | 1.5 s | none | 2,365 | 0 | passed | agrees |
| [`r-20261231-195036`](r-20261231-195036/summary.json) | 969682 | 19:51:07 | 17.7 s | 1.2 s | 1.3 s | 1.7 s | none | 2,694 | 0 | passed | agrees |

**Columns.** *Fault after* is how long after the first write the fault came. *Away for* is how long the service really gave no good answer. After a pause, that is much shorter than *Back after*, because the old copy goes on for a while. *First write confirmed after* counts from the fault: a client had to wait that long for the first confirmation from the new copy. In strict mode, the new copy first hears again what came after its snapshot, so this can be later than the first good answer. *Confirmed writes* are all writes of the run that a client was told are saved. *Second check* says whether a second program, which shares no code with Quorum, came to the same verdict.

## Inside each recovery

All times count from the fault. *Suspected*: Lifeline noticed that something is wrong. *Power off*: the old worker was seen without power, so the old copy can't take writes any more. *New copy started*: Lifeline began to restore the machine on the other worker. *Port moved*: clients are being led to the new copy. *Done*: the recovery is complete. *Off before the new copy* is what keeps promise 3: the old worker always has to be off first. *Snapshot's age* is how old the restored snapshot was when the fault came. Below zero, it was made just after the fault, which a pause allows. *Old worker back*: Quorum switched it on again, and the old copy must not come back with it.

### Power cut

| Run | Suspected | Power off | New copy started | Port moved | Done | Off before the new copy | Snapshot's age | Old worker back |
|---|---|---|---|---|---|---|---|---|
| `r-20261231-190309` | 0.42 s | 0.10 s | 0.46 s | 0.68 s | 1.28 s | 367 ms | 2.55 s | 23.29 s |
| `r-20261231-190753` | 0.41 s | 0.10 s | 0.46 s | 0.67 s | 1.27 s | 356 ms | 5.00 s | 23.72 s |
| `r-20261231-191251` | 0.46 s | 0.10 s | 0.51 s | 0.72 s | 1.37 s | 407 ms | 4.54 s | 23.02 s |
| `r-20261231-191744` | 0.52 s | 0.11 s | 0.57 s | 0.78 s | 1.42 s | 459 ms | 2.28 s | 23.62 s |
| `r-20261231-192237` | 0.53 s | 0.09 s | 0.57 s | 0.78 s | 1.50 s | 477 ms | 4.89 s | 23.96 s |
| `r-20261231-192726` | 0.48 s | 0.10 s | 0.54 s | 0.86 s | 1.55 s | 438 ms | 5.10 s | 23.94 s |
| `r-20261231-193219` | 0.43 s | 0.10 s | 0.48 s | 0.70 s | 1.43 s | 383 ms | 3.94 s | 23.97 s |
| `r-20261231-193705` | 0.52 s | 0.10 s | 0.57 s | 0.78 s | 1.46 s | 461 ms | 2.84 s | 24.26 s |
| `r-20261231-194157` | 0.38 s | 0.09 s | 0.43 s | 0.66 s | 1.19 s | 341 ms | 1.79 s | 22.94 s |
| `r-20261231-194646` | 0.46 s | 0.09 s | 0.50 s | 0.71 s | 1.42 s | 405 ms | 3.72 s | 23.78 s |

### Network cut

| Run | Suspected | Power off | New copy started | Port moved | Done | Off before the new copy | Snapshot's age | Old worker back |
|---|---|---|---|---|---|---|---|---|
| `r-20261231-190416` | 2.88 s | 2.93 s | 3.02 s | 3.23 s | 3.91 s | 87 ms | 4.23 s | 25.93 s |
| `r-20261231-190907` | 3.00 s | 3.08 s | 3.14 s | 3.46 s | 4.02 s | 64 ms | 0.32 s | 25.87 s |
| `r-20261231-191403` | 3.01 s | 3.08 s | 3.14 s | 3.35 s | 3.92 s | 63 ms | 3.90 s | 26.00 s |
| `r-20261231-191855` | 2.88 s | 2.93 s | 3.02 s | 3.23 s | 3.79 s | 87 ms | 5.23 s | 26.52 s |
| `r-20261231-192351` | 3.02 s | 3.07 s | 3.16 s | 3.37 s | 4.09 s | 84 ms | 2.29 s | 26.45 s |
| `r-20261231-192836` | 2.88 s | 2.93 s | 3.01 s | 3.23 s | 3.91 s | 85 ms | 0.82 s | 25.51 s |
| `r-20261231-193327` | 2.93 s | 3.03 s | 3.07 s | 3.30 s | 4.07 s | 39 ms | 3.96 s | 26.06 s |
| `r-20261231-193812` | 2.89 s | 2.98 s | 3.02 s | 3.24 s | 3.93 s | 41 ms | 1.61 s | 26.28 s |
| `r-20261231-194310` | 2.87 s | 2.94 s | 3.00 s | 3.22 s | 3.84 s | 63 ms | 0.44 s | 25.49 s |
| `r-20261231-194754` | 3.01 s | 3.08 s | 3.14 s | 3.37 s | 4.06 s | 62 ms | 2.11 s | 26.71 s |

### Paused worker program

| Run | Suspected | Power off | New copy started | Port moved | Done | Off before the new copy | Snapshot's age | Old worker back |
|---|---|---|---|---|---|---|---|---|
| `r-20261231-190527` | 7.02 s | 9.56 s | 9.64 s | 9.86 s | 10.55 s | 80 ms | 1.96 s | 33.10 s |
| `r-20261231-191018` | 12.42 s | 14.98 s | 15.05 s | 15.27 s | 15.97 s | 66 ms | 3.56 s | 41.36 s |
| `r-20261231-191514` | 12.30 s | 14.88 s | 14.93 s | 15.15 s | 15.85 s | 51 ms | 2.18 s | 38.37 s |
| `r-20261231-192007` | 9.25 s | 11.82 s | 11.89 s | 12.11 s | 12.79 s | 69 ms | -0.28 s | 35.11 s |
| `r-20261231-192500` | 8.14 s | 10.19 s | 10.28 s | 10.51 s | 11.16 s | 86 ms | 1.34 s | 33.22 s |
| `r-20261231-192948` | 12.73 s | 14.80 s | 14.88 s | 15.09 s | 15.93 s | 71 ms | 2.25 s | 37.79 s |
| `r-20261231-193437` | 11.33 s | 13.42 s | 13.46 s | 13.67 s | 14.47 s | 36 ms | 3.65 s | 36.14 s |
| `r-20261231-193925` | 7.54 s | 10.09 s | 10.17 s | 10.38 s | 11.27 s | 75 ms | 1.44 s | 33.32 s |
| `r-20261231-194421` | 11.20 s | 13.75 s | 13.84 s | 14.05 s | 14.90 s | 88 ms | 2.27 s | 36.98 s |
| `r-20261231-194908` | 13.76 s | 16.33 s | 16.39 s | 16.62 s | 17.53 s | 62 ms | 1.22 s | 39.56 s |

### Power cut, strict mode

| Run | Suspected | Power off | New copy started | Port moved | Done | Off before the new copy | Snapshot's age | Old worker back |
|---|---|---|---|---|---|---|---|---|
| `r-20261231-190644` | 0.50 s | 0.09 s | 0.55 s | 0.77 s | 1.86 s | 458 ms | 2.90 s | 24.38 s |
| `r-20261231-191140` | 0.42 s | 0.10 s | 0.48 s | 0.80 s | 1.99 s | 375 ms | 3.80 s | 25.00 s |
| `r-20261231-191632` | 0.48 s | 0.10 s | 0.53 s | 0.75 s | 1.77 s | 429 ms | 1.27 s | 24.23 s |
| `r-20261231-192124` | 0.52 s | 0.10 s | 0.58 s | 0.79 s | 1.98 s | 481 ms | 2.15 s | 24.53 s |
| `r-20261231-192618` | 0.45 s | 0.09 s | 0.51 s | 0.82 s | 1.74 s | 412 ms | 1.93 s | 24.36 s |
| `r-20261231-193105` | 0.53 s | 0.10 s | 0.57 s | 0.79 s | 1.89 s | 476 ms | 1.42 s | 24.65 s |
| `r-20261231-193554` | 0.34 s | 0.10 s | 0.40 s | 0.61 s | 1.98 s | 298 ms | 4.10 s | 23.73 s |
| `r-20261231-194042` | 0.48 s | 0.09 s | 0.53 s | 0.75 s | 1.96 s | 437 ms | 2.48 s | 24.35 s |
| `r-20261231-194538` | 0.37 s | 0.10 s | 0.42 s | 0.64 s | 1.73 s | 322 ms | 2.81 s | 23.81 s |
| `r-20261231-195036` | 0.47 s | 0.09 s | 0.52 s | 0.73 s | 1.95 s | 424 ms | 3.06 s | 25.09 s |

**No run failed, and none broke off without a verdict.**

## The test machine during the runs

While each run was measured, Quorum looked once a second at how long the machine's processors waited. At worst, 0.7% of a second was taken by other machines on the same hardware, and 34.8% was spent waiting for the disk.

More than 5% in: [`r-20261231-191018`](r-20261231-191018/summary.json) (0.5% taken, 34.8% waiting), [`r-20261231-191140`](r-20261231-191140/summary.json) (0.7% taken, 11.9% waiting).

## How we checked the results

- **Quorum judged each run** only from what was recorded, after the run was over.
- **A second program worked out all five promises again** from the raw files. It shares no code with Quorum, and it isn't in this repository. It agrees with 40 of 40 runs.
- **The copies are the originals.** The files were packed on the test machine, and the checksum was the same on both sides.
- **No keys are in the files.** The runs were searched for the cluster's keys before they left the test machine.
- **The report agrees.** `cargo run -p resurgo-report -- --check` compares the README with these runs, on every pull request.

## What Quorum said about each run

Word for word, from each `summary.json`.

<details><summary>Power cut</summary>

**[`r-20261231-190309`](r-20261231-190309/summary.json)**: pass

1. All 131 writes confirmed before the snapshot are there, and the memory was kept.
2. 131 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 565 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.1 s after the fault.
5. Strict mode was off.

**[`r-20261231-190753`](r-20261231-190753/summary.json)**: pass

1. All 207 writes confirmed before the snapshot are there, and the memory was kept.
2. 208 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 618 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. Strict mode was off.

**[`r-20261231-191251`](r-20261231-191251/summary.json)**: pass

1. All 223 writes confirmed before the snapshot are there, and the memory was kept.
2. 224 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 572 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. Strict mode was off.

**[`r-20261231-191744`](r-20261231-191744/summary.json)**: pass

1. All 213 writes confirmed before the snapshot are there, and the memory was kept.
2. 215 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 592 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.3 s after the fault.
5. Strict mode was off.

**[`r-20261231-192237`](r-20261231-192237/summary.json)**: pass

1. All 212 writes confirmed before the snapshot are there, and the memory was kept.
2. 212 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 606 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.5 s after the fault.
5. Strict mode was off.

**[`r-20261231-192726`](r-20261231-192726/summary.json)**: pass

1. All 133 writes confirmed before the snapshot are there, and the memory was kept.
2. 135 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 587 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.5 s after the fault.
5. Strict mode was off.

**[`r-20261231-193219`](r-20261231-193219/summary.json)**: pass

1. All 131 writes confirmed before the snapshot are there, and the memory was kept.
2. 132 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 576 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.4 s after the fault.
5. Strict mode was off.

**[`r-20261231-193705`](r-20261231-193705/summary.json)**: pass

1. All 132 writes confirmed before the snapshot are there, and the memory was kept.
2. 132 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 602 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.4 s after the fault.
5. Strict mode was off.

**[`r-20261231-194157`](r-20261231-194157/summary.json)**: pass

1. All 131 writes confirmed before the snapshot are there, and the memory was kept.
2. 131 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 558 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.1 s after the fault.
5. Strict mode was off.

**[`r-20261231-194646`](r-20261231-194646/summary.json)**: pass

1. All 140 writes confirmed before the snapshot are there, and the memory was kept.
2. 140 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 578 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.4 s after the fault.
5. Strict mode was off.

</details>

<details><summary>Network cut</summary>

**[`r-20261231-190416`](r-20261231-190416/summary.json)**: pass

1. All 136 writes confirmed before the snapshot are there, and the memory was kept.
2. 137 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 568 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.8 s after the fault.
5. Strict mode was off.

**[`r-20261231-190907`](r-20261231-190907/summary.json)**: pass

1. All 209 writes confirmed before the snapshot are there, and the memory was kept.
2. 210 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 576 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.9 s after the fault.
5. Strict mode was off.

**[`r-20261231-191403`](r-20261231-191403/summary.json)**: pass

1. All 143 writes confirmed before the snapshot are there, and the memory was kept.
2. 144 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 613 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.9 s after the fault.
5. Strict mode was off.

**[`r-20261231-191855`](r-20261231-191855/summary.json)**: pass

1. All 142 writes confirmed before the snapshot are there, and the memory was kept.
2. 142 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 585 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.7 s after the fault.
5. Strict mode was off.

**[`r-20261231-192351`](r-20261231-192351/summary.json)**: pass

1. All 138 writes confirmed before the snapshot are there, and the memory was kept.
2. 138 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 573 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 4.1 s after the fault.
5. Strict mode was off.

**[`r-20261231-192836`](r-20261231-192836/summary.json)**: pass

1. All 206 writes confirmed before the snapshot are there, and the memory was kept.
2. 206 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 541 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.9 s after the fault.
5. Strict mode was off.

**[`r-20261231-193327`](r-20261231-193327/summary.json)**: pass

1. All 133 writes confirmed before the snapshot are there, and the memory was kept.
2. 133 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 575 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 4.0 s after the fault.
5. Strict mode was off.

**[`r-20261231-193812`](r-20261231-193812/summary.json)**: pass

1. All 212 writes confirmed before the snapshot are there, and the memory was kept.
2. 213 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 581 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.8 s after the fault.
5. Strict mode was off.

**[`r-20261231-194310`](r-20261231-194310/summary.json)**: pass

1. All 204 writes confirmed before the snapshot are there, and the memory was kept.
2. 204 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 559 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.7 s after the fault.
5. Strict mode was off.

**[`r-20261231-194754`](r-20261231-194754/summary.json)**: pass

1. All 222 writes confirmed before the snapshot are there, and the memory was kept.
2. 222 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 590 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 3.9 s after the fault.
5. Strict mode was off.

</details>

<details><summary>Paused worker program</summary>

**[`r-20261231-190527`](r-20261231-190527/summary.json)**: pass

1. All 198 writes confirmed before the snapshot are there, and the memory was kept.
2. 199 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 532 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 10.2 s after the fault.
5. Strict mode was off.

**[`r-20261231-191018`](r-20261231-191018/summary.json)**: pass

1. All 138 writes confirmed before the snapshot are there, and the memory was kept.
2. 138 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 537 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 15.6 s after the fault.
5. Strict mode was off.

**[`r-20261231-191514`](r-20261231-191514/summary.json)**: pass

1. All 131 writes confirmed before the snapshot are there, and the memory was kept.
2. 132 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 544 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 15.4 s after the fault.
5. Strict mode was off.

**[`r-20261231-192007`](r-20261231-192007/summary.json)**: pass

1. All 221 writes confirmed before the snapshot are there, and the memory was kept.
2. 222 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 538 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 12.5 s after the fault.
5. Strict mode was off.

**[`r-20261231-192500`](r-20261231-192500/summary.json)**: pass

1. All 214 writes confirmed before the snapshot are there, and the memory was kept.
2. 214 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 547 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 10.8 s after the fault.
5. Strict mode was off.

**[`r-20261231-192948`](r-20261231-192948/summary.json)**: pass

1. All 138 writes confirmed before the snapshot are there, and the memory was kept.
2. 139 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 518 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 15.5 s after the fault.
5. Strict mode was off.

**[`r-20261231-193437`](r-20261231-193437/summary.json)**: pass

1. All 134 writes confirmed before the snapshot are there, and the memory was kept.
2. 134 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 535 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 14.0 s after the fault.
5. Strict mode was off.

**[`r-20261231-193925`](r-20261231-193925/summary.json)**: pass

1. All 205 writes confirmed before the snapshot are there, and the memory was kept.
2. 205 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 512 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 10.8 s after the fault.
5. Strict mode was off.

**[`r-20261231-194421`](r-20261231-194421/summary.json)**: pass

1. All 149 writes confirmed before the snapshot are there, and the memory was kept.
2. 149 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 550 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 14.5 s after the fault.
5. Strict mode was off.

**[`r-20261231-194908`](r-20261231-194908/summary.json)**: pass

1. All 286 writes confirmed before the snapshot are there, and the memory was kept.
2. 286 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 524 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 17.1 s after the fault.
5. Strict mode was off.

</details>

<details><summary>Power cut, strict mode</summary>

**[`r-20261231-190644`](r-20261231-190644/summary.json)**: pass

1. All 441 writes confirmed before the snapshot are there, and the memory was kept.
2. 578 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1785 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. All 2368 confirmed writes are there. 136 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-191140`](r-20261231-191140/summary.json)**: pass

1. All 461 writes confirmed before the snapshot are there, and the memory was kept.
2. 637 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1809 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.3 s after the fault.
5. All 2449 confirmed writes are there. 176 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-191632`](r-20261231-191632/summary.json)**: pass

1. All 684 writes confirmed before the snapshot are there, and the memory was kept.
2. 744 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1749 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. All 2495 confirmed writes are there. 59 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-192124`](r-20261231-192124/summary.json)**: pass

1. All 703 writes confirmed before the snapshot are there, and the memory was kept.
2. 804 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1749 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.4 s after the fault.
5. All 2555 confirmed writes are there. 97 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-192618`](r-20261231-192618/summary.json)**: pass

1. All 440 writes confirmed before the snapshot are there, and the memory was kept.
2. 527 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1826 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. All 2353 confirmed writes are there. 86 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-193105`](r-20261231-193105/summary.json)**: pass

1. All 688 writes confirmed before the snapshot are there, and the memory was kept.
2. 761 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1736 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.4 s after the fault.
5. All 2499 confirmed writes are there. 69 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-193554`](r-20261231-193554/summary.json)**: pass

1. All 461 writes confirmed before the snapshot are there, and the memory was kept.
2. 645 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1752 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. All 2402 confirmed writes are there. 182 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-194042`](r-20261231-194042/summary.json)**: pass

1. All 669 writes confirmed before the snapshot are there, and the memory was kept.
2. 784 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1727 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.3 s after the fault.
5. All 2515 confirmed writes are there. 113 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-194538`](r-20261231-194538/summary.json)**: pass

1. All 439 writes confirmed before the snapshot are there, and the memory was kept.
2. 579 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1781 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.1 s after the fault.
5. All 2365 confirmed writes are there. 139 calls that reached the old copy after the snapshot began put it to the test.

**[`r-20261231-195036`](r-20261231-195036/summary.json)**: pass

1. All 715 writes confirmed before the snapshot are there, and the memory was kept.
2. 851 writes of the old copy survived, each with all the earlier ones of its client.
3. The new copy has all 1840 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.
4. The first good answer came 1.2 s after the fault.
5. All 2694 confirmed writes are there. 134 calls that reached the old copy after the snapshot began put it to the test.

</details>

## Do it yourself

Each folder has everything that was recorded about its run: the plan, what each client was told (`history.jsonl`), what the probe heard (`probe.jsonl`), what the service still had at the end (`stored.json`), Lifeline's log and its record of the recovery, and the verdict (`summary.json`).

From the root of this repository, on a host with [the test cluster](../README.md#build-the-test-cluster):

```bash
cargo run --release -p resurgo-quorum -- run --fault power             # a new run; also network and pause
cargo run --release -p resurgo-quorum -- run --fault power --strict
cargo run --release -p resurgo-quorum -- replay r-20261231-190309      # the same fault at the same moment as in a saved run
```

A replay repeats the plan, not the result: real servers never behave exactly the same twice.
