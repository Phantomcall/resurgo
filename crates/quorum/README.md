# Quorum

**Quorum breaks a real cluster on purpose, records what happened, and decides from that record whether Resurgo kept its five promises.**

Lifeline claims that it can save machines from a dead server. Quorum tries to prove that false. When it honestly can't, that is our proof.

Isaac owns it, together with [`scripts/`](../../scripts/README.md) (Q1 to Q8 in the [PRD](../../docs/Resurgo-PRD.pdf)). It makes and judges whole runs with each of [the three faults](#the-three-faults), with and without strict mode, and with [a second failure](#the-harder-cases) in the middle of a recovery. `quorum demo` shows one live. This page says how it works, and why.

## What it is not

- **Not part of recovery.** It never helps Lifeline. If a recovery needs a hand, the run has failed.
- **Not a voting system.** "Quorum" often means servers agreeing by majority. Nothing votes here.
- **Not a test of virtax.** We don't attack the control server or the shared storage. Resurgo doesn't claim to survive losing them.
- **Not the report.** It saves runs. `crates/report` turns them into the README's tables.

## Words we use

| Word | Meaning |
|---|---|
| Worker | A server that runs machines. The test cluster has two: worker-0 and worker-1. |
| Machine | A virtual machine on a worker. In our tests, it runs the demo service. |
| Snapshot | A machine's memory and disks at one instant. Virtax calls it a point. It is of use only once it is ready: fully in shared storage. |
| Old copy, new copy | The machine before the recovery, and the one restored from a snapshot |
| Confirmed write | A write that the client was told is saved |
| History | What the clients were told: one line for each call, in `history.jsonl` |
| Stored log | What the service still has after the recovery, in `stored.json` |
| Fault | The damage we do on purpose |
| Run | One experiment, from a healthy cluster to a verdict |
| Evidence | Everything recorded during a run. The verdict comes from this and nothing else. |
| Seed | A number that decides when a run's faults happen, so that a run can be repeated |

## One run

1. **Prepare.** Both workers are healthy. The demo service runs, is protected, and has ready snapshots.
2. **Load.** Clients write numbered records and log every call. A probe asks the service for `GET /memory` every 200 ms, and waits 1 second at most. In strict mode, the clients write through the proxy, but the probe goes past it. There are 24 clients and not 8, and each waits a random moment between writes (`--pause 1s`). More clients put more writes at risk at the moment of the fault, and only those can show a broken proxy.
3. **Break.** Quorum causes one fault, at the moment that the seed gives.
4. **Wait.** Lifeline recovers with no help, or a time limit ends the run.
5. **Bring the old worker back.** The old copy must not come back with it. So Quorum asks that worker's kernel how many machines it runs, and writes straight to the old copy's address.
6. **Read back.** Quorum asks the service for every write it still has. This comes after the last write of all.
7. **Judge.** The checker compares what clients were told with what survived.
8. **Save.** Everything goes into `results/<run>/`, also when the run failed.

## The three faults

| Fault | What we do | Why it is a different test |
|---|---|---|
| `power` | Kill the worker's process at once, like pulling its plug | The old copy is gone at that moment. This is the plain case. |
| `network` | Cut the worker off from the network | The old copy still runs, but nobody can reach it |
| `pause` | Freeze virtax's worker program | The worker looks dead, but the old copy may still run and take writes. This is the hardest test of "one copy". |

## The harder cases

`--then` lets a second thing go wrong in the middle of the recovery:

| `--then` | After | What we do | What has to happen |
|---|---|---|---|
| `lifeline-dies` | `power` | Kill Lifeline while it restores the machine or moves its traffic, and start it again a second later | It goes on where it was. It must not start a second copy. |
| `new-worker-dies` | `power` | Cut the power of worker-1 too, while the new copy is being started there. 5 seconds later, turn worker-0 on again, as a person would | The recovery waits, and then ends on worker-0. Only one copy runs. |
| `old-worker-returns` | `network`, `pause` | Undo the fault as soon as Lifeline suspects that the worker is dead, or up to 1.5 s later. After `network` it suspects that when the worker has not answered for 0.5 s, and cuts its power 2.5 s later. A paused worker still answers, so there virtax has to say it, and Lifeline waits 2 s more | Lifeline cuts the power all the same and restores the machine, or it calls the recovery off and touches nothing. Both are right, but never two copies. |

The seed decides about the second moment too, and `quorum replay` repeats it.

- **It has to hit the middle.** Quorum looks into Lifeline's record right after the event, or asks whether the old worker still has power. If the recovery was over, the run breaks off and says that it came too late. Such a run could only prove something about an ordinary fault.
- **Lifeline has to have noticed.** If the old worker is back in time, its copy goes on, whatever Lifeline does. So the run passes only if Lifeline says that it called the recovery off, in its record or its log. In the log, "the worker is alive again" and "the server answers again" count only within 6 seconds of the suspicion, because a Lifeline that ignores a dead worker says that too, only later. One that crashed or slept never passes.
- **Both kernels are counted.** At the end, Quorum asks both workers how many machines they run, and takes off those from before the run. More than one is a second copy, whatever virtax and Lifeline say. None at all means that the count itself is wrong, and then promise 3 isn't judged.
- **`new-worker-dies` needs both workers empty.** It cuts the power of both, so Quorum refuses to start while anybody else has a machine on one of them.
- **Promise 4 isn't judged after `new-worker-dies`.** The test cluster has only two workers, so nothing can come back before a person turns one on. The run says so, and the time.
- **They are saved apart**, in `results/manual-harder-cases/`, also the failed ones. The report skips that folder, so none of them ever counts as one of the published runs.

## What snapshots cost

**21 to 24% of the writes, for a new service at full speed, measured over 30 seconds.** The loss grows as the service holds more: in a test of 4 minutes, with snapshots alone, it was 44%. `quorum cost` measures how much the same clients can write in three cases: to a machine without Resurgo, with it, and in strict mode. It breaks nothing.

| Writes a second | Without Resurgo | With Resurgo | Strict mode |
|---|---|---|---|
| 8 clients | 1,947 | 1,488 (-23.6%) | 378 (-80.6%) |
| 64 clients | 4,480 | 3,462 (-22.7%) | 374 (-91.7%) |

**Strict mode stops at about 370 writes a second, however many clients there are.** The proxy sends one write after the other, and the service only answers once a write is on disk, so each takes about 2.5 ms. Clients that pause hardly notice: with 24 of them that wait up to a second between writes, a reply usually took 4 to 7 ms. With `--hold`, the first version of strict mode, it was 21 writes a second with 8 clients, and 98 with 64.

These are from 18 measurements on 30 December. 18 more from the day before gave nearly the same without strict mode. [Their README](../../results/manual-snapshot-cost/README.md) has the delays, where the lost writes go, and what we don't know yet.

**The memory is the reason.** After a snapshot, the first change to each piece of memory is slow. So the loss depends on how much memory a service touches, and less on how often there is a snapshot: with 10 seconds between them instead of 5, it was still 36 to 41%.

This is how it is measured:

- **The clients don't pause.** In a run, each waits up to a second between two writes, so a run's 16 writes a second say how long they wait, and not how fast the service is.
- **With 8 clients, and with 64.** In strict mode the proxy sends one write after the other, so more clients don't get more done, and each only waits longer. One number alone wouldn't show that.
- **Three rounds, each in another order.** The rented host is slower at some times than at others. Each case comes first, second and third once, so a slow minute can't always hit the same one. The table shows the middle round, and the lowest and the highest.
- **Each time a new machine.** It gets 5 seconds to warm up, and then 30 seconds count. That is time for six snapshots in normal mode.
- **A measurement has to show what it says.** If no snapshot was ready while Lifeline protected the machine, or somebody took one while nobody should, there are no numbers.

Each measurement is saved in `results/manual-snapshot-cost/`, which the report skips: what was going to happen in `measurement.json`, and the numbers in `cost.json`. Its history is up to 28 MB, so git leaves it out.

## The five promises

The promises are quoted from section 5 of the PRD. The last column is how the judge decides.

| Promise | It fails if |
|---|---|
| **1. Bounded loss.** Every write confirmed before the restored snapshot began is still there. | One of those writes is missing or has the wrong text. Or `started_at` from `GET /memory` changed, so the machine restarted and lost its memory. |
| **2. No holes.** If a write confirmed by the old copy survived, all of that client's earlier ones did too. | A write confirmed by the old copy survived, but an earlier one from the same client did not |
| **3. One copy.** The old and new copies never both accept writes. | A write that was sent after the old copy's power was off is confirmed but missing, so another copy took it. That includes writes that we send straight to the old address. Or the old worker runs a machine again once it is back. Or Lifeline began to restore while the old worker was still on. Or both workers together run more than one copy. |
| **4. Automatic return.** The service answers again without human help, within 30 seconds of the failure. | There is no good answer within 30 seconds of the fault. Only requests sent after the power-off was confirmed count. |
| **5. Strict mode.** No confirmed write is ever lost when a worker dies. | Any confirmed write is missing. Checked only when strict mode is on. |

A run passes only if every promise that applies passes and nothing is **strange**: damage in the service's log that no promise is about. That is a write stored twice, a missing index, a wrong text, a write that nobody sent, or an index that the client wasn't told.

Seven details that are easy to get wrong:

- **Numbers may skip after a recovery.** A client may have writes 1 to 500, lose 501 to 547, and carry on with 548. That is the loss promise 1 allows, not a hole. So promise 2 looks only at writes that the old copy confirmed.
- **The old copy ends when its power-off is confirmed, not when the cut starts.** It can go on confirming writes in between. On a real run, splitting too early reported holes that weren't there.
- **The new copy has the old one's address.** So a direct write that is accepted after the recovery proves nothing by itself. What counts is whether the new copy has it.
- **A recovery that was called off has no new copy.** If the old worker is back before Lifeline cuts its power, nothing is restored. Then exactly one copy may run, the old one, and every confirmed write has to be there.
- **A lost write can come back late.** After a network cut, a client's attempts can be on their way for many seconds. If the old copy confirms the last attempt and dies, an earlier one can still reach the new copy, which gives the write another index. That looks like a hole, or like damage. The judge counts such a write as lost, but only if everything fits: the old copy confirmed it after the restored snapshot began, it has another index than the client was told, and an earlier attempt got no answer. In strict mode it is never allowed.
- **An index may repeat.** The service can give a lost write's index to a later one. So writes are matched by client and number, never by index.
- **Quorum can't see that the strict proxy told a write twice.** The demo service stores a repeat once, and gives its first index again. A write that is lost or out of place does show, because then the indexes differ. That none is repeated is checked by [the proxy's own tests](../proxy/README.md#tests), with a service whose answers depend on every write before.

## Rules

1. **Don't take Lifeline's word.** What Quorum can see for itself, such as when the power went off, it sees for itself. A checker that trusts what it is testing proves nothing. Lifeline's word can only count against it: it says when it began to restore, and that must not be before the old worker was off. If it says that it called a recovery off, that is one more thing the run needs, and never enough: Quorum also has to see that the power was never cut and that the old copy is the only one.
2. **No evidence is never a pass.** With too little to go on, a promise is `not_run`, and a run with an unchecked promise doesn't pass. This happened on 26 December: `strict-094103` found "0 lost", but it could not have found a loss. In strict mode, the old copy must have confirmed a write after the restored snapshot began, because only such a write can be lost. One that still waited in the proxy doesn't count. Times that contradict each other, such as a power-off before the fault, are no evidence either.
3. **Judging is separate from breaking.** The checker sees only evidence. It has no network, files or clock of its own. So it treats a live run, a saved run and a made-up one the same.
4. **A damaged file is refused. Damaged data is judged.** If our own record lost lines, we can't judge the run. If the service gives back the wrong text, it broke a promise, and the run has to say so.
5. **The checker is tested too.** We feed it runs that are broken on purpose. If it passes one, the checker is wrong.
6. **A seed repeats the plan, not the result.** A replay does the same faults at the same offsets. Real servers never behave exactly the same twice. We replayed [`r-20261228-175805`](../../results/r-20261228-175805/summary.json) as [`r-20261228-184656`](../../results/r-20261228-184656/summary.json): the fault came 10,888.4 ms after the first write in the old run, and 10,888.6 ms in the new one. But virtax noticed the dead worker 2 s later, so the service was back after 11.7 s and not 9.6 s.
7. **Failed runs stay.** They are saved and shown, never removed.

## What the PRD asks for

| | We must deliver | Done when | Priority |
|---|---|---|---|
| Q1 | One script that builds the test cluster from nothing | A teammate runs it on another computer without help | Must |
| Q2 | Power control for each worker: off, on, status | It says "off" only when the server's process is really gone | Must |
| Q3 | Three faults: power cut, network cut, paused worker program | Each runs from one command, and its exact time is logged | Must |
| Q4 | A checker for promises 1 to 4, and 5 in strict mode | It catches a lost write, a hole, two copies and a late return | Must |
| Q5 | Save every run, and replay one by its id | `quorum replay <id>` repeats the same faults at the same offsets | Must |
| Q6 | One command for the judged scenario | `quorum demo` runs load, power cut, recovery and check, then prints pass or fail | Must |
| Q7 | The cost of snapshots | Throughput with and without Resurgo is in `results/` | Should |
| Q8 | Harder cases: a second failure during a recovery, and the old worker returning in the middle of one | Promise 3 holds in both | Should |

Nobody starts a Should before gate 4 has passed.

### Commands

```
quorum run --fault power|network|pause [--then EVENT] [--strict] [--seed N]
quorum replay <run-id>
quorum demo
quorum cost [--rounds N]
quorum clean <run-id>
```

All three faults work on the real cluster, with and without `--strict`. `quorum` stands for `target/release/quorum`, in the repository's folder on the cluster's host, after `cargo build --release -p resurgo-quorum`.

- **`quorum run`** first checks that the cluster is healthy, has enough free space, that nobody else works on it, and that no earlier run left anything in it. If not, it says what is wrong and changes nothing. It removes what it made, however it ends. It exits with 0 if every promise was kept, 1 if not, 2 if there is no verdict, and 3 if cleaning up failed, whatever the verdict is. Every error ends with what to do next.
- **`--strict`** also tests [the strict proxy](../proxy/README.md). Quorum builds it, starts it on ports 7700 and 7701 of `127.0.0.1`, and stops it at the end. What it said is in the run's `proxy.log`. If it doesn't start, the run breaks off before the fault.
- **`--then`** adds one of [the harder cases](#the-harder-cases).
- **`quorum demo`** is `quorum run --fault power --strict`, shown live. It takes about a minute and a half. It is saved, judged and cleaned up like any other run, and exits with the same codes. It fits in 80 columns, with or without colour.
- **`quorum replay`** makes a new run from a saved one's plan. The old run isn't changed. The code can be newer than the old run's, and then Quorum says so.
- **`quorum cost`** measures [what snapshots cost](#what-snapshots-cost). A round takes about 5 minutes, and there are three if you don't say otherwise. `--rounds 0` only shows what is saved, and needs no cluster. It exits with 0, with 2 if something failed, and with 3 if cleaning up failed.
- **`quorum clean`** is only for a run or a measurement whose Quorum was killed, or failed to clean up. It also stops that run's Lifeline and strict proxy, which work on without Quorum. It refuses while any other Quorum, Lifeline or strict proxy runs.

A run that broke off has no `summary.json`, but a `broke-off.txt` that says why. We [stopped three real runs](../../results/manual-2026-12-28-stopped-runs/README.md) in the middle of a recovery, and nothing was left in the cluster after any of them.

### What a demo looks like

It has four parts: load, power cut, recovery and check. The verdict comes last. This is from [`r-20261229-012846`](../../results/r-20261229-012846/summary.json), with some lines left out:

```
2. Power cut
[01:29:11] worker-0 is off. Now Lifeline is alone

3. Recovery
[01:29:12]    1 s     287 writes confirmed   service: no answer
[01:29:13]    2 s     287 writes confirmed   service: no answer
[01:29:24] Lifeline's recovery rec_1798507763640 is done
[01:29:25]   14 s     287 writes confirmed   service: ANSWERS AGAIN
[01:29:26]   15 s     314 writes confirmed   service: answers

PASSED: the service came back by itself after 13.0 s, with its memory.
No confirmed write was lost.
```

The seconds count from the power cut. The lines come from the same files that are judged afterwards. Quorum reads them once a second, so the screen can show the return a second or two late. The verdict has the exact time.

### The runs we owe

At least 40, all made after the code freeze:

| Fault | Strict mode | Runs |
|---|---|---|
| Power cut | No | 10 |
| Network cut | No | 10 |
| Paused worker program | No | 10 |
| Power cut | Yes | 10 |

## How it fits with the others

| From or to | What |
|---|---|
| Jason, to us | The demo service, and the load clients with their call history |
| David, to us | Lifeline, the thing under test, and its record of each recovery |
| Us, to Patrick | `results/<run>/summary.json`, plus `recovery.json` for the timeline |

Quorum and the load clients run on the host, outside the cluster, so a power cut never stops them. It also means they share one clock.

`summary.json` is a shared contract (section 8 of the PRD). Tell the other three before changing it:

```json
{ "run": "r-0012", "fault": "power", "strict": false, "seed": 7, "commit": "…",
  "fault_at": "…", "first_good_answer_ms": 0, "first_confirmed_write_ms": 0,
  "data_lost_ms": 0, "writes_confirmed": 0,
  "promises": { "1": "pass", "2": "pass", "3": "pass", "4": "fail", "5": "not_run" },
  "reasons": { "1": "All 174 writes confirmed before the snapshot are there, and the memory was kept.", "2": "…" },
  "strange": [],
  "recovery": "rec_0007", "result": "fail" }
```

`first_confirmed_write_ms` is the time from the fault to the first write that the new copy confirmed. It is `null` if there was none, but the field is always there. In strict mode it comes later than the first good answer, because the new copy catches up first, and the probe goes past the proxy.

`data_lost_ms` is the time from the last confirmed write that survived to the fault. After a pause, the old copy goes on confirming writes until its power is off, and those are lost too. Then it is the time to the last of them. It is 0 if no confirmed write of the old copy was lost.

`reasons` says in one sentence why each promise has its outcome. `strange` has what no promise covers but should not happen, such as a write stored with the wrong text. Anything in it fails the run.

`crates/report` refuses a run that contradicts itself, such as a pass with a promise that failed or wasn't checked.

## The shape of the code

| Part | Job | Needs a cluster | Code |
|---|---|---|---|
| **Break** | Turns a seed into a plan, and carries it out | To carry it out | `run.rs` for the order of a run, and one file for each step in `run/`. All three faults |
| **Measure** | Finds out what snapshots cost | To carry it out | `run/cost.rs`, and one file for each job in `run/cost/` |
| **Watch** | Collects the evidence: calls, probe answers, power, snapshots, the recovery | Yes | `watch/` for what goes on during a run, and `lab/` for asking the cluster |
| **Read** | Reads the evidence, and refuses damaged files | No | `history.rs`, `stored.rs` and `damage.rs` |
| **Judge** | Turns evidence into five verdicts, and the numbers for the report | No | `evidence.rs`, `judge.rs`, and one file for each promise in `judge/` |
| **Keep** | Saves a run, and finds it again | No | `keep.rs`, and one file for each job in `keep/` |

They meet in one place, the evidence. Break and Watch produce it, Keep stores it, Read checks it, and Judge decides from it. So each part can be built and tested without the others, and Read and Judge can come first.

Each file does one job, and its first line says what. The reader starts at [`src/lib.rs`](src/lib.rs).

## What we found out

From virtax 0.1.21's docs and source and our own scripts, read on 27 December. The team has moved to 0.1.23 since.

**A pause leaves the old copy running.** A worker runs two services, `virtax-storage` and `virtax-worker`, and each machine is a process of its own, `virtax-vmm`. The docs say that machines' traffic continues while `virtax-worker` is away. So we freeze only `virtax-worker`, with [`scripts/pause`](../../scripts/README.md). We freeze it and don't kill it, because systemd starts a killed one again after 2 seconds. On 29 December we tried it by hand, without Lifeline: in 60 seconds, the old copy confirmed all 227 writes sent to it, 112 of them straight to its own address. Virtax called the worker dead after 12.6 seconds.

**A pause loses the most, because the old copy looks fine to its clients.** In five pauses on 29 December, the service was back after 11.9 to 18.5 s, and all promises of normal mode were kept. But the last 13.0 to 19.0 s of work were lost, 213 to 303 confirmed writes: all that the old copy confirmed until Lifeline turned its worker off (the longest: [`r-20261229-082642`](../../results/r-20261229-082642/summary.json)). In five network cuts, it was 1.0 to 3.3 s, or 14 to 53 writes, and the service was back after 10.9 to 15.9 s (the longest: [`r-20261229-082133`](../../results/r-20261229-082133/summary.json)).

**Strict mode closes that gap after a pause too.** In [`r-20261229-075231`](../../results/r-20261229-075231/summary.json), 0 of 1,254 confirmed writes were lost, although the old copy went on for 15.2 s. 24 writes were at risk, and the proxy confirmed none of them too early. That run still says `fail`, because promise 5 was `not_run`: Quorum only counted writes sent before the fault, and here the restored snapshot was newer than that. Now it counts all that reached the old copy, and the same evidence passes. The verdicts of the 19 other runs saved by then stay as they were. A new strict pause with that rule passed: 0 of 1,233 were lost, and again 24 were at risk ([`r-20261229-083142`](../../results/r-20261229-083142/summary.json)). After a strict network cut, 0 of 1,110 were lost ([`r-20261229-075357`](../../results/r-20261229-075357/summary.json)).

**A network cut needs its own repair.** We take the worker's network link on the host down, with [`scripts/link`](../../scripts/README.md). `power on` doesn't bring that link up again, so Quorum does. A run doesn't begin while a link is down.

**Only a power cut ends the old copy at once.** After the other faults it runs on, until Lifeline turns its worker off. So from the fault on, Quorum asks 20 times a second whether the worker is off, and never waits for a slow answer. It notes when the worker was last on and when it was off. If it never was off, but a snapshot was restored, there are two copies. If Lifeline began to restore before the worker was off, both could run at once. In strict mode only these times show that, because no write is confirmed or lost meanwhile. In our 13 network cuts and pauses, the worker was off first every time.

**A snapshot's time is safe to compare with, after a correction.** The control server sets it when it accepts the request, before the worker takes the snapshot. So it is never later than the snapshot itself. But it is ctl-0's clock, and the clients use the host's. So every run measures the difference: never more than 4.4 ms in our 30 full runs, and each measurement is right to within 3.2 ms. Lifeline also removes older snapshots, so we write their times down during the run.

**The new copy takes over the old one's address.** In [`names-195654`](../../results/manual-2026-12-26-review-fixes/names-195654/log), `shop-0` stayed at `10.128.0.4` with the same memory through every power cut. Only the cluster's own servers may open a connection to a machine's own address. The host is not one of them, so we ask from ctl-0. That has worked in every run so far.

**A history compresses to a ninth.** One minute at 1,900 writes a second is 17 MB, or 1.9 MB compressed (measured on made-up lines in the same format). Over 40 runs that is still 76 MB. At 200 writes a second it would be about 8 MB. With `--pause 1s`, 8 clients write at most about 16 times a second, so size is no problem there: a whole saved run is about 240 kB. In strict mode, with 24 clients, it is about 450 kB. So 40 of them are about 12 MB.

**Lifeline's own watch cut the time to about a second.** On 30 December, the service was back 1.0 to 1.3 s after each of six power cuts and 3.6 to 3.9 s after each of five network cuts. With virtax's word alone, power cuts had taken 8.6 to 18.9 s. In the eight strict ones of [these thirteen runs](../../results/manual-2026-12-30-catch-up/README.md), 0 of 21,031 confirmed writes were lost.

**Strict mode needs more clients.** Promise 5 is only checked if a write reached the old copy after the restored snapshot began. After a power cut or a network cut, that is only possible until the fault. But with `--hold`, a client mostly waits. Such a run doesn't pass, however good the proxy is. We looked at 7,140 moments of our 12 strict runs, as if the power had been cut there. With 8 of the clients, no write would have been at risk in about 1 % of them. With all 24, that never happened. In the 12 real cuts, there were 9 to 20 such writes each time. A proxy that catches up lets far more through: in its first eight strict runs, 79 to 282 confirmed writes were at risk.

**Strict mode keeps its promise in ten power cuts in a row.** On 28 December, from [`r-20261228-224556`](../../results/r-20261228-224556/summary.json) to [`r-20261228-225925`](../../results/r-20261228-225925/summary.json), 0 of 11,690 confirmed writes were lost, and all five promises were kept each time. The service was back after 8.6 to 18.9 s, and confirmed a write again after 9.7 to 20.7 s. A reply took 0.55 to 0.59 s (median of each run), because it waits for a snapshot, and one of those takes about a third of a second.

**A broken proxy is found out.** We [put a mistake into the proxy](../../results/manual-2026-12-28-broken-proxy/README.md), so that it answered a little too early. It lost 12 of 1,721 confirmed writes. Quorum said that promise 5 was broken, and only that one.

**Others judge as we plan to.** [Jepsen](https://github.com/jepsen-io/jepsen), the best-known tool of this kind, also tells confirmed, failed and unknown calls apart, and answers "unknown" when the data was never read back. It also reports writes that nobody sent. We do that too.

## What we still have to find out

On the cluster:

1. Does the difference between the clocks of ctl-0 and the host change during a run? We measure it once in each.
2. The rented host sometimes loses processor time, or its disk stops for seconds. One recovery took 65.7 s because of it. Every run saves `st` and `wa` from `vmstat`, once a second. In our 30 full runs, the highest `st` was 2.8 % ([`r-20261229-083142`](../../results/r-20261229-083142/summary.json)) and the highest `wa` 10.8 % ([`r-20261228-225451`](../../results/r-20261228-225451/summary.json)). Those two were back after 11.8 and 12.7 s, faster than most. From which value on do we repeat a run, without hiding the first one?
