# Resurgo

When a virtax server dies, Resurgo brings its machines back on another server with their memory intact.

**[Watch the video](https://youtu.be/7YrNchzBemY)** (2:38), or **[play the recorded power cut](https://resurgo-virtax.vercel.app)** in your browser.

Virtax runs virtual machines on servers called workers. If a worker loses power, its machines stay down until somebody repairs it, and then they start from the beginning. Resurgo takes a snapshot of each protected machine every few seconds. When a worker dies, it makes sure the worker is really off, then restores the machines on a healthy worker from their newest snapshots. A restored machine carries on from that moment. It doesn't restart.

Resurgo has two parts:

- **Lifeline** takes the snapshots, notices the failure and runs the recovery.
- **Quorum** breaks servers on purpose, again and again, and checks what survived.

It works with standard virtax 0.1.23, and nothing has to be installed inside the machines it protects. It also passed [one run of each fault and one in strict mode on 0.1.29](results/manual-2026-12-31-virtax-0.1.29/README.md), the newest version on 31 December.

### For the judges

- **What it does with virtax.** It turns virtax's snapshots into recovery without a person. It uses points in shared storage, copies of frozen disks, public ports, internal names and worker health, all [through the Rust SDK](crates/lifeline/src/virtax_cluster.rs). Virtax itself is unchanged.
- **Why that is hard.** A dead server and one that is only cut off look the same from outside, and two running copies would ruin the data. So Resurgo makes sure that the power is off, [step by step](crates/lifeline/src/recover.rs), and survives a crash of its own at every step. And a snapshot is always a few seconds old. In strict mode, Resurgo [tells the new copy every later write again](crates/proxy/src/catch_up.rs), in order and exactly once, and checks each answer.
- **How we know that it works.** Quorum cuts real power, then compares what the machine still knows with what each client was told. [Every run is saved](results/), also the failed ones, and one command repeats any of them. It also works on a computer that isn't ours: in [a strict run on GitHub](https://github.com/Phantomcall/resurgo/actions/runs/53135649377), the service was back 1.3 s after the power cut, and none of 2,344 confirmed writes was lost. [The attempt before it](https://github.com/Phantomcall/resurgo/actions/runs/53133038939) stopped before the power cut, because its first test machine didn't answer in time. To start one yourself, see [the workflow](.github/workflows/power-cut.yml).
- **How it differs from its neighbours.** Understudy and Outlive also bring a machine back with its memory, and both keep a live copy of it on another server all the time. Resurgo needs only snapshots, runs nothing on the workers and changes nothing in virtax. In return, it needs a power switch for each worker, and its strict mode only covers HTTP services.

![A large puzzle cube, glowing red, lies half turned in dark water in front of an unlit city. Under the surface floats its copy, whole and in its own colours. The words beside it say: Bringing shop back.](docs/control-room.webp)

*The control room replaying a real power cut from 30 December, slowed down. The cube is the memory of a machine, and its copy in the water is its newest snapshot. Its server has just died, so the cube is dark red and stuck. Resurgo is starting the machine from the copy, on the other server. In truth, it answered again 1.1 seconds after the cut.*

## What is new

Virtax can already take a snapshot of a running machine, memory included, and keep it in storage that every worker can read. But when a worker dies, its docs say its machines "can't be started on another worker". Resurgo adds what is missing in between:

- **Recovery without a person, in seconds.** Virtax needs 8 to 15 seconds to notice that a worker is dead. Resurgo asks each worker and its power switch itself, and starts the machines somewhere else.
- **One copy, for certain.** It restores nothing until the dead worker's power is confirmed off. If it can't confirm that, it stops and tells you what to fix.
- **It survives its own crash.** Each step is saved before it starts, so a restarted Lifeline carries on from there.
- **Strict mode.** For services that can't lose anything they confirmed. A small proxy remembers what came after the last snapshots and tells the new copy all of it again. Clients stay connected and hardly notice it.
- **Proof you can repeat.** Quorum breaks servers on purpose and checks five exact promises. Every run is saved, and failed ones are shown.

## Status

We built Resurgo for the virtax holiday hackathon in December 2026. This is what works:

| Part | State |
|---|---|
| Test cluster scripts | Working. [One command](#build-the-test-cluster) builds the cluster and tests it with a power cut. |
| Lifeline | Working on the test cluster. On 30 December, [a machine answered again](results/manual-2026-12-30-catch-up/README.md) 1.0 to 1.3 s after each of six power cuts, and 3.6 to 3.9 s after each of five network cuts. See also [its first tests](results/manual-2026-12-26-lifeline/README.md), and [the bugs we found after them, acted out before and after the fix](results/manual-2026-12-26-restore-fixes/README.md). |
| Strict mode | Working on the test cluster. In [eight runs with all three faults](results/manual-2026-12-30-catch-up/README.md), 0 of 21,031 confirmed writes were lost. After a power cut, a write was confirmed again after 1.3 to 2.5 s. Its first version, which is now [`--hold`](crates/proxy/README.md#when-to-use---hold), lost 0 of 14,493 in twenty power cuts, [ten](results/manual-2026-12-27-gate-4/README.md) and [ten more](crates/quorum/README.md#what-we-found-out). |
| Demo service and load clients | Working. The service stores numbered writes, and the clients send them and record every answer. See [the service](crates/kv-demo/README.md) and [the clients](crates/load/README.md). |
| Report generator | Working |
| Control room | Working on live, recorded and sample data. [The status API](crates/api/README.md) that it reads takes its answers from Lifeline and virtax, and was watched during [two real power cuts](crates/api/README.md#live). |
| Quorum | Working for all three faults: a power cut, a network cut and a frozen worker program. [It makes whole runs](crates/quorum/README.md) on the test cluster, judges them, saves them, and can repeat a saved one. `quorum demo` [shows one live](crates/quorum/README.md#what-a-demo-looks-like). In [fifteen harder runs](results/manual-harder-cases/README.md), a second thing failed in the middle of the recovery. There was never a second copy. One of the fifteen is saved as failed, because of a mistake in Quorum itself. |

## What it promises

Quorum checks each promise on every run that it applies to.

| Promise | Exact meaning |
|---|---|
| 1. Bounded loss | Every write confirmed before the restored snapshot began is still there. |
| 2. No holes | If a write confirmed by the old copy survived, all of that client's earlier ones did too. |
| 3. One copy | The old and new copies never both accept writes. |
| 4. Automatic return | The service answers again without human help, within 30 seconds of the failure. |
| 5. Strict mode | No confirmed write is ever lost when a worker dies. |

In normal mode, work done since the last snapshot is lost. After a power cut or a network cut, that was 0.6 to 5.2 s in our fifteen runs. If only virtax's program stops, the old copy goes on until Lifeline turns its worker off, and [13 to 19 s were lost in our five runs](crates/quorum/README.md#what-we-found-out). The same can happen if a lost network is back just before the power-off: [15 s were lost in one such run](results/manual-harder-cases/README.md). Strict mode closes that gap: [a small proxy](crates/proxy/README.md) remembers every write since the last few snapshots, and tells the new copy all of them again before anybody else reaches it.

## Results

<!-- results: written by `cargo run -p resurgo-report`, don't edit by hand -->
**40 of 40 runs passed.** These are all the runs made after the code freeze (31 December 2026, 19:00 UTC). 46 runs made before it are not counted.

| Fault | Runs | Passed | Back after (median) | Back after (worst) | Data lost (median) | Data lost (worst) |
|---|---|---|---|---|---|---|
| Power cut | 10 | 10 | 1.3 s | [1.5 s](results/r-20261231-192237) | 4.0 s | [5.1 s](results/r-20261231-192726) |
| Network cut | 10 | 10 | 3.9 s | [4.1 s](results/r-20261231-192351) | 2.3 s | [5.4 s](results/r-20261231-191855) |
| Paused worker program | 10 | 10 | 14.3 s | [17.1 s](results/r-20261231-194908) | 16.5 s | [18.6 s](results/r-20261231-191018) |
| Power cut, strict mode | 10 | 10 | 1.2 s | [1.4 s](results/r-20261231-192124) | none | none |

“Back after” is the time from the fault to the first good answer. “Data lost” is the time from the last confirmed write that survived to the fault. After a pause, the old copy can go on confirming writes, and then it is the time to the last of those. “None” means that no confirmed write was lost. Each worst time links to its run.

In strict mode, the new copy first hears again every write that came after its snapshot. Only then does it answer clients. The first one after the fault was confirmed after 1.6 s (median) and [1.7 s](results/r-20261231-193554) (worst).

Strict mode makes replies a little slower, because writes go through a proxy, one at a time. Before the fault, a write was confirmed after 5 ms (median) and [374 ms](results/r-20261231-194538) (worst). Without strict mode, that took 5 ms (median) and [256 ms](results/r-20261231-191251) (worst).

| Promise | Kept | Broken | Not checked |
|---|---|---|---|
| 1. Bounded loss | 40 | 0 | 0 |
| 2. No holes | 40 | 0 | 0 |
| 3. One copy | 40 | 0 | 0 |
| 4. Automatic return | 40 | 0 | 0 |
| 5. Strict mode | 10 | 0 | 0 |

No counted run failed.

Code tested: `be9f5f6e0a03`.
<!-- end of results -->

Every number in this section comes from a saved run in [`results/`](results/). Failed runs are listed. We don't remove them, and we don't repeat them.

## How a recovery works

1. **Suspected.** The worker doesn't answer Lifeline any more, and its power switch says `off`, or it stays silent for 3 seconds. This only counts while another worker answers. If only virtax calls the worker dead, Lifeline checks again two seconds later. If the worker is alive again before its power is cut, nothing is moved.
2. **Fencing.** Lifeline powers the worker off and confirms that it is off. If it can't confirm, it stops here and raises an alert.
3. **Choosing.** For each protected machine, it picks the newest snapshot that is ready.
4. **Retiring.** It copies the snapshot's disks and tells virtax to stop the old machine for good, so the old copy can't start again when the worker returns.
5. **Restoring.** It starts the machine on a healthy worker from the snapshot.
6. **Rerouting.** It moves the public port and the internal name to the new copy, and waits until the service answers. In strict mode, the new copy first hears again every write that came after its snapshot.
7. **Done.** It records the timings and starts protecting the new copy.

The power-off matters most. A worker can look dead when only its network has failed, and its machines may still be running and taking writes. Powering it off is the only way to be sure there is one copy.

Lifeline saves each step to disk before it starts it. If Lifeline itself crashes, it carries on from that step.

## Run it

### Build the test cluster

You need an Ubuntu 24.04 host on x86-64 with `/dev/kvm`, nested virtualization, about 22 GB of free memory, 15 GB of free disk (22 GB to run Quorum too) and `sudo` without a password. The scripts change the host's network and packages, so use a machine you can throw away.

```bash
cp -r scripts ~/scripts && cd ~/scripts
./build.sh       # everything, in 6 to 8 minutes
```

With 16 GB of memory in all, add `--small`. It needs 12 GB free, and makes the servers smaller.

It checks the host before it changes anything. Then it builds three virtual servers, installs virtax on them, cuts the power of one and brings its machine back on the other. The last line says `BUILT` or `STOPPED`. [Our last build](results/manual-2026-12-28-build/README.md) took 6 min 22 s from nothing.

[scripts/README.md](scripts/README.md) says how to do it over SSH, what each script does, and how to clean up after a test.

### Break it yourself

Quorum breaks a server on purpose and checks what survived. Run it on the same host, from the root of a clone of this repository. You need 10 GB of disk that is still free after the build, which takes 10 GB itself. You also need a C compiler (`sudo apt-get install -y build-essential`) and [rustup](https://rustup.rs), which installs the right version of Rust the first time.

```bash
cargo run --release -p resurgo-quorum -- run --fault power
```

It starts the demo service on worker-0, with eight clients that write to it, and lets Lifeline protect it. Then it cuts the power of worker-0 at a random moment and compares what came back with what the clients were told. That takes a little over a minute, and a few more the first time, to build the programs. [One of our runs](results/r-20261230-152136/summary.json) ended like this:

```
    0.0 s  the power of worker-0 is cut
    0.6 s  Lifeline finds that worker-0 is dead
    0.6 s  Lifeline cuts the power of worker-0 to be sure
    0.6 s  the power is off. Lifeline picks the newest snapshot
    0.6 s  Lifeline copies its disks, and removes the old record
    0.6 s  Lifeline starts the machine on worker-1
    0.8 s  Lifeline sends its traffic to worker-1
    1.2 s  the service confirms a write again
    1.2 s  the service answers again

  1. Bounded loss      kept
  2. No holes          kept
  3. One copy          kept
  4. Automatic return  kept
  5. Strict mode       strict mode was off

PASSED: the service came back by itself after 1.2 s, with its memory.
It lost its last 4.8 s of work. Strict mode prevents that, and it was off.
```

Afterwards it removes what it made and turns worker-0 on again. The run stays in `results/`. To cut the power at the same moment as in a saved run, end the command with `-- replay r-20261230-152136` instead. If the cluster isn't ready, Quorum says why and changes nothing. [Its own page](crates/quorum/README.md) explains how it judges.

`--fault network` cuts worker-0 off from the network instead, and `--fault pause` freezes virtax's worker program on it. Add `--strict` to any of the three to test strict mode. That takes more disk, about 2 GB for every minute.

`--then` lets a second thing go wrong in the middle of the recovery. After a power cut, `--then lifeline-dies` kills Lifeline, and `--then new-worker-dies` also cuts the power of the server that is getting the machine. After the other two faults, `--then old-worker-returns` undoes the fault before Lifeline cuts the power. [What has to happen then](crates/quorum/README.md#the-harder-cases).

To watch it live, end the command with `-- demo` instead. That is the same power cut in strict mode, and each second it shows how many writes are confirmed and whether the service answers.

### Protect a machine

This is a recovery by hand, one step at a time, on the same host and with the same tools. Start from the root of this repository.

```bash
sudo mkdir -p /var/lib/resurgo && sudo chown "$USER" /var/lib/resurgo
export PATH="$HOME/.local/bin:$PATH" VIRTAX_API=10.77.0.10 VIRTAX_API_KEY="$(cat ~/cluster/virtax/.virtax-state/api-key)"
cargo build --release -p resurgo-lifeline
target/release/resurgo run
```

Then, in another terminal, in the same folder and after the same `export` line:

```bash
vx machine list                          # build.sh left one called shop-... on worker-1. Use its ID below
vx machine update mch_... --label resurgo/protect=true
target/release/resurgo status            # the first snapshot shows within 10 seconds
~/scripts/power off worker-1             # pull the plug on the worker it runs on
target/release/resurgo status            # after a few seconds, it runs on worker-0
~/scripts/power on worker-1              # switch the worker on again
```

`resurgo restore <machine>` restores one by hand. The settings are in [`resurgo.toml`](resurgo.toml), and [crates/lifeline/README.md](crates/lifeline/README.md) has the details.

### Open the control room

**[See it in your browser](https://resurgo-virtax.vercel.app)**, with nothing to install: the recorded power cut, and every saved run.

To run it yourself, you need Node 24. The recorded power cut needs no cluster:

```bash
cd web && npm install && npm run dev     # then open http://localhost:7610/#/recording
```

To watch your own cluster, start the status API on the host, next to `resurgo run`. Use another terminal, in the root of this repository and after the same `export` line as [above](#protect-a-machine):

```bash
cargo run --release -p resurgo-api       # start only one for each cluster
```

Then run the control room as before, and open http://localhost:7610. If it runs on another computer than the host, first open a tunnel there and leave it open: `ssh -L 7600:127.0.0.1:7600 HOST`.

**To watch a run of Quorum**, use that run's settings, because Quorum starts a Lifeline of its own for each run. Build the status API first with `cargo build --release -p resurgo-api`, since a run takes only about a minute. When Quorum says "The clients write", you have at least 10 seconds before the power cut:

```bash
target/release/resurgo-api --config "$(ls -d results/r-* | tail -1)/lifeline.toml"
```

For a run with `--then`, write `results/manual-harder-cases/r-*` in that command instead of `results/r-*`.

[web/README.md](web/README.md) explains what the picture means.

### Rebuild the results

```bash
cargo run -p resurgo-report              # rewrite the results above and the evidence data
cargo run -p resurgo-report -- --check   # change nothing, fail if they are out of date
cargo run -p resurgo-report -- --run ID  # one saved run: what happened, and which promises held
cargo test
scripts/tests/checks.sh                  # the scripts' own tests. They need jq and bc, and no cluster
```

If a saved run is incomplete or contradicts itself, the report names the file and the problem, and writes nothing.

## Limits

- Powering off a worker also stops the machines on it that Resurgo doesn't protect. They are not restored.
- Snapshots slow a busy service down. At full speed, our demo service took 21 to 24% fewer writes in its first half minute, and 44% fewer in a test of 4 minutes with snapshots alone. After each snapshot, the first change to every piece of memory is slow, so the loss grows with the memory that a service touches. A longer time between snapshots hardly helped. [What we measured, and what we don't know](results/manual-snapshot-cost/README.md).
- Strict mode covers one protected machine, and an HTTP service that gives the same answers to the same writes. It lets one write through after the other, which limits a busy service: ours took [about 370 writes a second](results/manual-snapshot-cost/README.md) in strict mode, and 1,947 to 4,480 without Resurgo. If the answers differ after a recovery, Resurgo raises an alert. For such a service, [the proxy can hold each reply](crates/proxy/README.md#when-to-use---hold) until a snapshot covers it, and then each reply takes about half a second.
- How fast a machine is back depends on what it runs, because its memory is only loaded when it is used. The times above are from our small demo service. Two machines with a Python service that changes 5 MB of memory a second [answered 4.0 and 4.5 s after a power cut](results/manual-2026-12-30-catch-up/README.md#two-machines-at-once).
- Protected machines need different names.
- After a recovery that failed, Resurgo takes no new snapshots of that machine until you act, so the good ones are kept. `resurgo status` says what to do.
- If a worker restarts while Lifeline isn't running, its machines can lose their memory. Resurgo then raises an alert and keeps the last good snapshots, but it doesn't restore by itself: run `resurgo restore`. The alert came in [all six tests](results/manual-2026-12-27-restart-fix/README.md). While Lifeline runs, it notices the silence itself: [in two tries](results/manual-2026-12-30-catch-up/README.md#a-server-that-is-on-again-after-a-moment), with the power off for 0.5 and 1.2 s, the machine came back on the other worker with its memory.
- A recovery keeps the old machine's disks. Remove them by hand.
- Snapshots fill virtax's shared storage. Each keeps about 128 MiB until the machine's disks are removed, which is about 1.5 GiB a minute in normal mode and 16 GiB in strict mode. When the storage is full, the machine freezes, and virtax still says that it runs. `resurgo status` then calls the last snapshot late. [What we measured, and what to do](results/manual-2026-12-28-storage/README.md).
- Public ports and internal names move with a machine. Virtax hosts and SSH gateways don't.
- Open network connections break during a recovery, and clients have to reconnect. In strict mode, clients are connected to the proxy, so theirs stay open.
- Resurgo can't undo messages, payments or emails that a machine already sent before it was restored to an earlier moment. In strict mode, catching up may send them again.
- Each machine has its own snapshots. There is no single moment shared by several machines.
- Resurgo doesn't survive the loss of the control server or the shared storage.
- virtax's `dead_after` has to be at least 15 seconds, as our scripts set it. Workers report every 10 seconds, and at 5 we saw healthy ones marked dead. If yours is above 30, set the same `dead_after` in `resurgo.toml`. Otherwise a restore by hand can start a second copy.

## Repository

| Folder | What is in it |
|---|---|
| [`crates/`](crates/) | The Rust programs |
| [`web/`](web/README.md) | The control room |
| [`scripts/`](scripts/README.md) | The test cluster and its power control |
| [`results/`](results/) | Every saved run |
| [`docs/`](docs/README.md) | The plan and the research behind it |

## Team

David, Jason, Isaac and Patrick.

## Licence

[MIT](LICENSE). The control room's fonts keep their own licence, the SIL Open Font License.
