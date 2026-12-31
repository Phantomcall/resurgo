# The small test cluster, 31 December 2026

`build.sh --small` makes the three virtual servers with 3, 4.5 and 4.5 GB of memory and 2 processors each, so that they fit on a computer with 16 GB. That is the size of [GitHub's free computers](https://docs.github.com/en/actions/reference/runners/github-hosted-runners), where the workflow [Power cut](../../.github/workflows/power-cut.yml) uses it.

We tried it on our test host first, and held everything (the three servers, the build and Quorum) to 4 processors and 15 GB. These runs are **not** Resurgo's final results: they are from before the code freeze, and from another size of cluster.

**All four runs passed, and in the three strict ones none of 7,462 confirmed writes was lost.** All times are in UTC.

| Run | Fault | Service back after | A write confirmed after | Confirmed work lost |
|---|---|---|---|---|
| [`r-20261231-123715`](r-20261231-123715/summary.json) | Power cut, strict | 1.4 s | 1.7 s | none of 2,555 |
| [`r-20261231-123857`](r-20261231-123857/summary.json) | Network cut, strict | 4.0 s | 4.7 s | none of 2,393 |
| [`r-20261231-124008`](r-20261231-124008/summary.json) | Power cut | 1.3 s | 1.6 s | 4.0 s |
| [`r-20261231-124118`](r-20261231-124118/summary.json) | Paused worker program, strict | 11.3 s | 12.3 s | none of 2,514 |

- **It is about as fast as the normal size**, which took [1.0 to 1.3 s after a power cut](../manual-2026-12-30-catch-up/README.md) the day before. Each number here is a single run.
- **It fits.** With the cluster running, the whole host used about 9.5 GB of memory, and nothing was stopped for lack of it. The cluster took 10 GB of disk.
- **The build took 6 min 31 s**, with [a power cut and a recovery by script](build.txt) at its end. That is as long as the normal size takes.
