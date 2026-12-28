# The second worker restarts during a recovery, on the test cluster, 27 December 2026

The open point from the review of #16, on real virtax 0.1.23 with `dead_after = 15`. Worker-0 loses its power. As soon as worker-1 has got the machine, worker-1 loses its power too and is switched on again 1 s later. These are **not** Resurgo's final results: Quorum did not run them.

| Version | Noticed | Good points left | Memory after `resurgo restore` | Run |
|---|---|---|---|---|
| `main` | **0 of 2** | none | nothing to restore from | `main-rare-121732` |
| The fix | 3 of 3 | 3 of 3 each time | back each time | `fix-rare-120926` |

With `main`, `resurgo status` said `protected` while the memory and every good point were gone.

In all of these runs, the recovery ended as failed, because worker-1 died before the service answered. The case where it ends as `done` was only seen in the simulated cluster.

Two power cuts with two machines also passed with the fix, 28 of 28 (`fix-cut-122217`).

## The first version of the fix had a gap

It passed in the simulated cluster, but failed here twice (`gap-rare-114821`). While a restored machine starts, virtax calls it `stopped` for a moment. Lifeline took that for a person stopping it, and forgot which boot to expect. It worked in `gap-trace-120010`, because that start took only 0.2 s. The simulated cluster now does the same as virtax, and the unit test fails without the correction.

Please note when reading the logs:

- `gap-rare-114821` was meant to test `main`. A Lifeline of the test before it, `gap-cut-114617`, was still running and did the work, so it shows the first version of the fix. Its log is in `gap-cut-114617/lifeline-log`.
- In `main-rare-113656` and `gap-rare-114040`, `second` cut worker-1's power too early because of a mistake in the test, so those parts show nothing. The `quick` parts are fine.
- `gap-cut-114617` failed after both recoveries were done: shop-0 did not answer another machine by its internal name within 3 s. The server was losing 32 to 41% of its CPU time during the test. The cause is not proven. It did not happen again in `fix-cut-122217`.

## A quick stop and start by a person

The other open point was a false alert when someone stops a machine and starts it again within half a second. That did not happen in six tries (`quick` in `main-rare-113656` and `gap-rare-114040`). `tests/phases.py` asked virtax all the time: after a stop and start, the machine was called `stopped` for 9 and 14 s. Lifeline looks every half second, so it sees that.

`tests/` needs the other files from the [first tests](../manual-2026-12-26-lifeline/tests/).
