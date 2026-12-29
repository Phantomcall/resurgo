# Lifeline on the test cluster, 26 December 2026

Lifeline against real virtax 0.1.21, with real power cuts. These are **not** Resurgo's final results: Quorum did not run them, and strict mode used a stand-in for Jason's proxy.

Setup: the cluster from `scripts/` on one boxd machine (8 CPUs, 32 GB). The protected machine has 1 CPU and 512 MB. The scripts are in `tests/`.

| Requirement | Result | Runs |
|---|---|---|
| L1 label | Passed. First snapshot 0.9 s after labelling. | `label-085137` |
| L2, L3: 200 snapshots back to back | Passed what L3 asks: all 200 made in 52 s, 3 points left, a further capture works. **But the service barely answered**, with a gap of 13.4 s. See below. | `gate2_fast-105801` (earlier: `gate2_fast-085222`, gap 32 s) |
| L2, L3: 200 snapshots, 5 s apart | Passed on the second try, 4 of 4: all 200 made in 995 s under load, none skipped, never more than 4 points, 3 left, longest gap 1.1 s. | `gate2-104028` |
| The same, first try | All 200 made, but **2 of 4 checks failed** because of stalls. | `gate2-095216` |
| L4 blips and a restart of ctl-0 | Passed. No recovery. | `calm-091659` |
| L5 broken power control | Passed. Nothing restored, alert shown. | `broken-091445` |
| L4 to L8, power cut with two machines | Passed, 14 of 14. Answers again after 13.0 s and 13.2 s. | `cut-085751` |
| L9 Lifeline killed at every step | Passed, 42 of 42 and 14 of 14. | `kill-090410`, `kill-091132` |
| L10 strict mode, 4 power cuts | Passed, 16 of 16. 0 of 1,733 confirmed writes lost. Writes confirmed again after 12.1 to 17.1 s. | `strict-094517` |
| L10 control: replies not held | 4,104 of 43,525 confirmed writes lost, so the check does notice a loss. | `strict_free-094417` |
| L12 restore by hand | Passed, 4 of 4. About 19 s. | `byhand-091917` |

## Why it stalled

There are two separate causes.

**1. The boxd machine's disk sometimes freezes.** `host-disk` in each later run records the host's disk every second.

- At 10:57:14 in `gate2-104028`, 192 writes were waiting and none finished for over 2 s.
- In `gate2_fast-105739`, one tiny write took 11.4 s. **Lifeline was not running yet.** virtax then said that no worker had room, and the test could not start.
- The load is small: about 40 MB every 5 s. The delay is below our virtual machine, so its reason cannot be seen from inside.
- It comes and goes. `gate2-103302` (60 snapshots) had none.
- In the first try (`gate2-095216`), 19 of 201 snapshots took 1 to 11.7 s, and the service once gave no answer for 6.2 s. Seven of the 19 overlap a slow write on the host, and none of the 182 normal ones do. Lifeline lost sight of the cluster three times and virtax reported a worker as dead, but no recovery started.

We first planned to repeat a final run in which the disk froze. On 29 December we decided against it: a run that has a verdict is never repeated, whatever the reason. For every second of a run, Quorum now saves in `host.jsonl` how much of the time the host waited for its disk.

**2. Snapshots without any pause starve the service.** In `gate2_fast-105801` the disk did not freeze, yet the service gave only 72 answers to the probe in 52 s. Each snapshot holds up requests for about half a second, and the next one began at once. Strict mode avoids this in part: once a reply waits, it leaves half of a snapshot's time before the next. With the default of 5 s this does not happen.

## Cost of strict mode

| 8 clients | Writes a second | Median reply |
|---|---|---|
| No proxy, no snapshots | about 1,900 | 4 ms |
| Strict mode | 9 to 12 | 690 to 840 ms |

Requests that go past the proxy suffer as well: 24% to 58% were answered within 1 s.

## Runs that failed because of the test

- `label-085039`: it looked for the wrong field in virtax's answer.
- `kill-090000`: it missed a step that lasts a few milliseconds.
- `strict-092125`: reading the service's log timed out, so lost writes were not checked.
- `strict-094103`: it ended on a 1 s timeout. **Its "0 lost" does not count**, because the check could not fail then.

`linger-*` tried how long to wait between a held reply and the next snapshot. `gate2-085618` is a short repeat with 40 snapshots. One run of `gate2` was stopped by hand and is left out.

The cluster survives a stop of the host: `1-servers.sh`, then `power on` for each server, had it back in about 20 s.
