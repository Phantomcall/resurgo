# A second failure in the middle of a recovery (Q8)

Real servers can fail twice. In these runs, something else goes wrong while Lifeline is still recovering. Quorum made them on `quorum-lab` on 29 December, with virtax 0.1.23. All times are in UTC.

**They don't count as published runs.** The report skips this folder. The [Quorum README](../../crates/quorum/README.md#the-harder-cases) says what each case does and what has to happen.

| Run | Mode | What happened | Back after | Work lost | Verdict |
|---|---|---|---|---|---|
| `r-20261229-105812` | normal | Lifeline died while it restored | 18.4 s | 2.6 s | pass |
| `r-20261229-105945` | normal | Lifeline died while it moved the traffic | 13.6 s | 1.2 s | pass |
| `r-20261229-110448` | strict | Lifeline died while it restored | 13.2 s | **none**, 767 writes | pass |
| `r-20261229-110829` | normal | The new worker died too | 53.3 s, with help | 3.0 s | pass |
| `r-20261229-111033` | normal | The new worker died too | 58.2 s, with help | 1.8 s | pass |
| `r-20261229-111240` | strict | The new worker died too | 59.6 s, with help | **none**, 965 writes | pass |
| `r-20261229-110117` | normal | The network was back 1.4 s after Lifeline suspected the worker | 11.2 s | 15.0 s | pass |
| `r-20261229-110642` | strict | The network was back after 0.4 s | 17.1 s | **none**, 808 writes | pass |
| `r-20261229-110246` | normal | The frozen program ran again after 0.9 s | never away | none | **fail**, our mistake |
| `r-20261229-111712` | normal | The same again, with Quorum corrected | never away | none | pass |

- **"With help"**: both workers were off, so nothing could come back before a person turned one on. Quorum does that after 5 seconds, and the worker needs about half a minute to start. So promise 4, the automatic return, isn't judged there.
- **Two ends are right when the old worker comes back.** After the network cuts, Lifeline cut its power all the same and restored the machine. After the pauses, it saw that the worker was alive, and touched nothing.
- **15.0 s lost after a network cut** is much, but no broken promise. The worker was back for 0.6 s before its power was cut, and the old copy confirmed writes in that time. They were made after the last snapshot, so they are gone. Only strict mode prevents that.

## Five more with the faster recovery, 30 December

Since that day, Lifeline sees for itself that a server is gone, and the strict proxy no longer holds replies. These runs are from `resurgo-test`, also with virtax 0.1.23. All five passed.

| Run | Mode | What happened | Back after | Work lost | Verdict |
|---|---|---|---|---|---|
| `r-20261230-152530` | strict | Lifeline died while it restored | 1.0 s | **none**, 2,779 writes | pass |
| `r-20261230-152646` | strict | The new worker died too | 24.3 s, with help | **none**, 3,495 writes | pass |
| `r-20261230-153459` | strict | The network was back 1.4 s after the cut | never moved | **none**, 4,539 writes | pass |
| `r-20261230-153654` | normal | The network was back 2.0 s after the cut | never moved | none | pass |
| `r-20261230-154416` | strict | The frozen program ran again before Lifeline acted | never away | **none**, 4,274 writes | pass |

- **A network that is back in time costs nobody the power.** Lifeline suspected the worker after half a second and acts after 3. The network was back before that, so it touched nothing.
- **Two more tries have no verdict, and each showed us a mistake.** In `r-20261230-152852`, Lifeline had cut the power before the network came back, because Quorum still waited for virtax's report first. Now it waits for Lifeline's own suspicion. In `r-20261230-153927`, the worker refused Quorum's SSH connection: Lifeline's watch asked on port 22 five times a second, and newer SSH servers lock out a host that does that. Now it asks on a port where nothing listens.

## The run that failed

`r-20261229-110246` failed because of Quorum, and not because of Lifeline. The worker was alive again at the very look at which Lifeline would have cut its power. Lifeline rightly did nothing, and all 1507 writes are there. But it says that in other words than after a shorter alarm: "the worker is alive again", and not "false alarm". Quorum only knew the second one, so it took the recovery for one that never came.

`f52cdfd` corrects that. Judged again with it, the run passes. Its files stay as they were saved, with the verdict of that day.

## Three runs that were refused

At first, Quorum refused the three runs in which both workers die: worker-1 still ran a machine from an older test, and the run would have cut the power under it. We stopped that machine for these runs, and started it again afterwards.

## What we checked beside Quorum

- **Every number was worked out again** from the raw files, by a script that shares no code with Quorum. It agrees with all ten.
- **Never two copies.** A second script counted the machines in the kernels of both workers, about twice a second. No look found a copy on both. When a worker's power was cut by Lifeline, the restore began 80 and 88 ms after that was seen.
- **The judge can fail these runs.** We damaged copies of their files in 14 ways, such as a missing write, a second copy, or a Lifeline that says nothing. None of them passed.
- **Nothing was left behind** in the cluster after any run.

What this doesn't show: the frozen program was never tried in strict mode, and each case ran only two or three times, always on this one cluster.
