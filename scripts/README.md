# Test cluster scripts

They build the cluster that we test on, and break it on purpose. Isaac owns them (Q1 to Q3 in the PRD).

`build.sh` makes three virtual servers on one Linux host and installs virtax 0.1.23 on them: `ctl-0` (control, ingress, shared storage), `worker-0` and `worker-1`.

## What the host needs

- Ubuntu 24.04 on x86-64 with `/dev/kvm` and nested virtualization. Tested on a boxd machine with 8 CPUs and 32 GB.
- About 22 GB of free memory and 15 GB of free disk. For long tests in strict mode, 2 GB more for every minute.
- `sudo` without a password

On a computer with 16 GB of memory, use `./build.sh --small`. It needs 12 GB of free memory, because the three servers get 3, 4.5 and 4.5 GB in place of 4, 8 and 8. [It passed all three faults](../results/manual-2026-12-31-small-cluster/README.md) with 4 processors and 15 GB. Our other measurements are from the normal size. [`power-cut.yml`](../.github/workflows/power-cut.yml) uses the small one on GitHub's computers.

The scripts change the host: they install packages, add a network bridge and firewall rules, and add a line to `~/.ssh/config`. Use a machine you can throw away.

## Run

Steps 1 and 2 run on your laptop, and step 3 on the host. If the host is the computer in front of you, run `cp -r scripts ~/scripts` from the root of this repository and go to step 3.

**1. On your laptop, copy the scripts to the host.** Do it from the root of this repository. If the host already has a `~/scripts`, rename that first, so that old files don't mix with new ones.

```bash
scp -r scripts you@host:                           # any host
boxd machine cp -r scripts MACHINE:/home/boxd/     # a boxd machine
```

**2. On your laptop, connect to the host.** After this, what you type runs on the host.

```bash
ssh you@host                       # any host
boxd machine connect MACHINE       # a boxd machine
```

**3. On the host, build the cluster.** Run these one at a time:

```bash
tmux new -A -s build               # keeps the build running if your connection drops
```

```bash
cd ~/scripts && ./build.sh         # everything, in 6 to 8 minutes
```

If the connection drops, connect again and run the `tmux` command again: it brings you back to the build. To scroll up in `tmux`, press `Ctrl`+`b`, then `[`. Press `q` to stop scrolling.

`build.sh` checks the host before it changes anything, and says what is missing. Then it runs three scripts, and stops at the first one that fails. The last line says `BUILT` or `STOPPED`, also when you stop it with `Ctrl`+`C`. Everything is in `~/cluster`, with what it printed in `build-….log`.

You can also run the three yourself, on the host:

```bash
./1-servers.sh      # packages, Ubuntu image, network, disks (under a minute)
./2-virtax.sh       # start the servers, set up storage, install virtax (about 5 minutes)
./3-gate1.sh        # one test: snapshot, power cut, restore, report (about 90 seconds)
```

To cut the power of a server, like pulling its plug, use `./power off worker-0`. It also has `on` and `status`. To cut a worker off from the network, like pulling its cable, use `./link down worker-0`. It runs on, but nobody can reach it. Connect it again with `./link up worker-0`, because `power on` doesn't do that. `./link status worker-0` says how it is. To freeze virtax's worker program there, use `./pause on worker-0`, and `./pause off worker-0` to let it go on. The machines on that worker run on meanwhile, and virtax calls the worker dead.

`run.sh` deletes the `shop-…` machines left by earlier tests, then runs `3-gate1.sh` and writes its output to `~/cluster/3.log`.

## Where things are

The numbered scripts are short lists. Each line in them loads one file, which does one job and says so in its first line.

| Folder | What is in it |
|---|---|
| `lib/` | What the scripts share: names, the virtax version, how to reach the servers and `vx`, the check of the host, the wait for the servers, and how a build ends |
| `steps/` | The jobs of `1-servers.sh` and `2-virtax.sh`, such as `network.sh` and `storage.sh` |
| `gate1/` | The parts of `3-gate1.sh`, one file for each of its three checks, and `app.py`, the small machine that it protects |
| `tests/` | `checks.sh` tries the checks on made-up results, such as a machine that never comes back. It needs no cluster and changes nothing. |

So when `2-virtax.sh` stops after `shared storage`, look in `steps/storage.sh`. The pieces are not made to run alone: they use what the ones before them set.

## Clean up after every test

**Snapshots fill the shared storage, and a full one freezes every machine that writes**, while virtax still says `running`. Each snapshot keeps about 128 MiB until its machine's disks are removed. That is 1.5 GiB a minute in normal mode and 16 GiB in strict mode ([measurements](../results/manual-2026-12-28-storage/README.md)).

- **After a test, remove its machine, its points and its disks.** `vx disk list --unused` shows the disks that are left, also those of earlier recoveries. The room is free again within a second.
- **Before a test, look at `vx cluster pool` and `df -h`.** This host's own disk doesn't get its room back, so it can fill up as well.
- **If a machine is frozen**, `./power off` its worker. Lifeline then starts it on the other one.
- `1-servers.sh` makes the storage 2 TiB. Only what is written takes room on the host. A cluster built with the older scripts has 200 GiB, which one machine fills in about 6 minutes in strict mode. `build.sh` refuses to go on with one: build a new cluster.

## Good to know

- `3-gate1.sh` ends without an error only if the machine answers again, with the same memory, and exactly one copy runs, on worker-1. For the copies it asks both virtax and the servers themselves. Its last line says `GATE 1 PASSED` or `GATE 1 FAILED`, also when you stop it.
- `2-virtax.sh` stops at a server that isn't ready, and says which one and where to look.
- Ubuntu's automatic updates are off in the three servers, so that none starts in the middle of a test.
- `3-gate1.sh` is a test script, not Lifeline. It protects one machine, and it doesn't handle a failure in the middle of a recovery.
- `dead_after` is 15 seconds on purpose. Workers report every 10 seconds, so a lower value marks healthy workers as dead.
- `./watch 10.77.0.100:30001 [history.jsonl]` shows a power cut from the outside, one line a second: whether the [demo service](../crates/kv-demo/README.md) answers, and whether it still has its memory. Two seconds after a recovery, it asks the service for all its writes and says whether a confirmed one is missing. Start it before the power cut. We film our video with it.
- After the host was stopped, run `1-servers.sh`, then `power on` for `ctl-0`, `worker-0` and `worker-1`. In [David's tests](../results/manual-2026-12-26-lifeline/README.md), that had the cluster back in about 20 seconds.
- To move to another virtax version, build a new cluster: `power off` all three servers, rename `~/cluster` to `~/cluster-old`, then run `build.sh`. It refuses to build over a cluster of another version, because we haven't tried to upgrade one in place.
- If `boxd` often says `can't reach boxd.sh: its name doesn't resolve` while the rest of your internet works, your router may not answer all of its lookups. On Ubuntu, `sudo resolvectl dns CARD 1.1.1.1` on your laptop asks another server until you reconnect. `ip route show default` shows the name of your network card, after `dev`.
- `power` looks for the cluster in `~/cluster`. Another user, or `sudo`, has another home folder, so set `CLUSTER_DIR` for them. Without it, `power` answers `unknown`, and Lifeline then restores nothing.
- `~/cluster/virtax/.virtax-state` holds the cluster's keys. Never commit it.
