# Test cluster scripts

A first version, written to prove that a virtax machine can be restored on another server. Isaac owns these (Q1 to Q3 in the PRD).

They build three virtual servers on one Linux host and install virtax 0.1.23 on them: `ctl-0` (control, ingress, shared storage), `worker-0` and `worker-1`.

## What the host needs

- Ubuntu 24.04 on x86-64 with `/dev/kvm` and nested virtualization. Tested on a boxd machine with 8 CPUs and 32 GB.
- About 22 GB of free memory and 15 GB of free disk. For long tests in strict mode, 2 GB more for every minute.
- `sudo` without a password

The scripts change the host: they install packages, add a network bridge and firewall rules, and add a line to `~/.ssh/config`. Use a machine you can throw away.

## Run

The scripts expect to be in `~/scripts` on the host. They keep everything else in `~/cluster`.

```bash
./1-servers.sh      # packages, Ubuntu image, network, disks (under a minute)
./2-virtax.sh       # start the servers, set up storage, install virtax (about 5 minutes)
./3-gate1.sh        # one test: snapshot, power cut, restore, report (about 90 seconds)
./power off worker-0    # kill a server at once, like pulling its plug. Also: on, status
```

`run.sh` deletes the `shop-…` machines left by earlier tests, then runs `3-gate1.sh` and writes its output to `~/cluster/3.log`.

## Clean up after every test

**Snapshots fill the shared storage, and a full one freezes every machine that writes**, while virtax still says `running`. Each snapshot keeps about 128 MiB until its machine's disks are removed. That is 1.5 GiB a minute in normal mode and 16 GiB in strict mode ([measurements](../results/manual-2026-12-28-storage/README.md)).

- **After a test, remove its machine, its points and its disks.** `vx disk list --unused` shows the disks that are left, also those of earlier recoveries. The room is free again within a second.
- **Before a test, look at `vx cluster pool` and `df -h`.** This host's own disk doesn't get its room back, so it can fill up as well.
- **If a machine is frozen**, `./power off` its worker. Lifeline then starts it on the other one.
- `1-servers.sh` makes the storage 2 TiB. Only what is written takes room on the host. A cluster built with the older scripts has 200 GiB, which one machine fills in about 6 minutes in strict mode. Build a new cluster to change that.

## Good to know

- `3-gate1.sh` is a test script, not Lifeline. It protects one machine, and it doesn't handle a failure in the middle of a recovery.
- `dead_after` is 15 seconds on purpose. Workers report every 10 seconds, so a lower value marks healthy workers as dead.
- `./watch 10.77.0.100:30001 [history.jsonl]` shows a power cut from the outside, one line a second: whether the [demo service](../crates/kv-demo/README.md) answers, and whether it still has its memory. Start it before the power cut. We film our video with it.
- After the host was stopped, run `1-servers.sh`, then `power on` for `ctl-0`, `worker-0` and `worker-1`. In [David's tests](../results/manual-2026-12-26-lifeline/README.md), that had the cluster back in about 20 seconds.
- To move to another virtax version, build a new cluster: `power off` all three servers, rename `~/cluster` to `~/cluster-old`, then run `1-servers.sh` and `2-virtax.sh`. We haven't tried to upgrade a cluster in place.
- `power` looks for the cluster in `~/cluster`. Another user, or `sudo`, has another home folder, so set `CLUSTER_DIR` for them. Without it, `power` answers `unknown`, and Lifeline then restores nothing.
- `~/cluster/virtax/.virtax-state` holds the cluster's keys. Never commit it.
