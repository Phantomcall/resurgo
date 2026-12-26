# Resurgo

When a virtax server dies, Resurgo brings its machines back on another server with their memory intact.

Virtax runs virtual machines on servers called workers. If a worker loses power, its machines stay down until somebody repairs it, and then they start from the beginning. Resurgo takes a snapshot of each protected machine every few seconds. When a worker dies, it makes sure the worker is really off, then restores the machines on a healthy worker from their newest snapshots. A restored machine carries on from that moment. It doesn't restart.

Resurgo has two parts:

- **Lifeline** takes the snapshots, notices the failure and runs the recovery.
- **Quorum** cuts the power on purpose, again and again, and checks what survived.

It works with standard virtax 0.1.21, and nothing has to be installed inside the machines it protects.

## Status

Resurgo is being built for the virtax holiday hackathon. This is what exists today:

| Part | State |
|---|---|
| Test cluster scripts | Working |
| Recovery run by hand, from a script | Working. See the [first power-cut tests](results/manual-2026-12-26/README.md). |
| Report generator | Working |
| Control room | Design in progress, on sample data |
| Lifeline, Quorum, demo service, strict mode | Not built yet. The text below describes the plan. |

## What it promises

Quorum checks each promise on every run that it applies to.

| Promise | Exact meaning |
|---|---|
| 1. Bounded loss | Every write confirmed before the restored snapshot began is still there. |
| 2. No holes | If a client's write survived, all its earlier confirmed writes did too. |
| 3. One copy | The old and new copies never both accept writes. |
| 4. Automatic return | The service answers again without human help, within the time we publish. |
| 5. Strict mode | No confirmed write is ever lost when a worker dies. |

In normal mode, work done since the last snapshot is lost. Strict mode closes that gap: a small proxy holds each reply until a snapshot that covers it is safe in shared storage. Replies are slower, but nobody is told "saved" about something that could still be lost.

## Results

<!-- results: written by `cargo run -p resurgo-report`, don't edit by hand -->
No counted runs yet. Only runs made after the code freeze (30 December 2026, 19:00 UTC) count.
<!-- end of results -->

Every number in this section comes from a saved run in [`results/`](results/). Failed runs are listed, not removed.

## How a recovery works

1. **Suspected.** Virtax reports the worker as dead. Lifeline checks again two seconds later.
2. **Fencing.** Lifeline powers the worker off and confirms that it is off. If it can't confirm, it stops here and raises an alert.
3. **Choosing.** For each protected machine, it picks the newest snapshot that is ready.
4. **Retiring.** It copies the snapshot's disks and removes the old machine's record, so the old copy can't start again when the worker returns.
5. **Restoring.** It starts the machine on a healthy worker from the snapshot.
6. **Rerouting.** It moves the public port and the internal name to the new copy.
7. **Done.** It records the timings and starts protecting the new copy.

The power-off matters most. A worker can look dead when only its network has failed, and its machines may still be running and taking writes. Powering it off is the only way to be sure there is one copy.

Lifeline saves each step to disk before it starts it. If Lifeline itself crashes, it carries on from that step.

## Run it

### Build the test cluster

You need an Ubuntu 24.04 host on x86-64 with `/dev/kvm`, nested virtualization, about 22 GB of free memory, 15 GB of free disk and `sudo` without a password. The scripts change the host's network and packages, so use a machine you can throw away.

```bash
cp -r scripts ~/scripts && cd ~/scripts
./1-servers.sh   # three virtual servers, a network and disks: under a minute
./2-virtax.sh    # shared storage and virtax: about 5 minutes
./3-gate1.sh     # one power cut and one recovery: about 90 seconds
```

[scripts/README.md](scripts/README.md) explains each script and what hasn't been tested.

### Rebuild the results

You need [rustup](https://rustup.rs). It installs the right version of Rust the first time.

```bash
cargo run -p resurgo-report              # rewrite the results above and the evidence data
cargo run -p resurgo-report -- --check   # change nothing, fail if they are out of date
cargo test
```

If a saved run is incomplete or contradicts itself, the report names the file and the problem, and writes nothing.

## Limits

- Powering off a worker also stops the machines on it that Resurgo doesn't protect. They are not restored.
- Open network connections break during a recovery. Clients have to reconnect.
- Resurgo can't undo messages, payments or emails that a machine already sent before it was restored to an earlier moment.
- Each machine has its own snapshots. There is no single moment shared by several machines.
- Resurgo doesn't survive the loss of the control server or the shared storage.
- Don't add a disk to a machine while it is protected. A snapshot taken right after can fail to start ([virtax issue #2058](https://github.com/boxd-sh/virtax/issues/2058)).
- Workers report to virtax every 10 seconds, so `dead_after` has to stay at 15 seconds or more. We saw healthy workers marked dead at 5.

## Repository

| Folder | What is in it |
|---|---|
| [`crates/`](crates/) | The Rust programs |
| [`scripts/`](scripts/README.md) | The test cluster and its power control |
| [`results/`](results/) | Every saved run |
| [`docs/`](docs/README.md) | The plan and the research behind it |

## Team

David, Jason, Isaac and Patrick.
