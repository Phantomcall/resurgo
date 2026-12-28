# Test cluster scripts

A first version, written to prove that a virtax machine can be restored on another server. Isaac owns these (Q1 to Q3 in the PRD).

They build three virtual servers on one Linux host and install virtax 0.1.23 on them: `ctl-0` (control, ingress, shared storage), `worker-0` and `worker-1`.

## What the host needs

- Ubuntu 24.04 on x86-64 with `/dev/kvm` and nested virtualization. Tested on a boxd machine with 8 CPUs and 32 GB.
- About 22 GB of free memory and 15 GB of free disk
- `sudo` without a password

The scripts change the host: they install packages, add a network bridge and firewall rules, and add a line to `~/.ssh/config`. Use a machine you can throw away.

## Run

First, copy the scripts to `~/scripts` on the host. If that folder is already there, rename it, so that old files don't mix with new ones. From the root of this repository, use one of these:

```bash
cp -r scripts ~/scripts                            # the host is this computer
scp -r scripts you@host:                           # the host is another computer
boxd machine cp -r scripts MACHINE:/home/boxd/     # the host is a boxd machine
```

Then, on the host:

```bash
tmux new -s build               # keeps the build running if your connection drops
cd ~/scripts && ./build.sh      # everything, in about 8 minutes
```

If the connection drops, connect again and run `tmux attach -t build`.

`build.sh` checks the host before it changes anything, and says what is missing. Then it runs three scripts, and stops at the first one that fails. The last line says `BUILT` or `STOPPED`. Everything is in `~/cluster`, with what it printed in `build-….log`.

You can also run the three yourself:

```bash
./1-servers.sh      # packages, Ubuntu image, network, disks (under a minute)
./2-virtax.sh       # start the servers, set up storage, install virtax (about 5 minutes)
./3-gate1.sh        # one test: snapshot, power cut, restore, report (about 90 seconds)
```

To cut the power of a server, like pulling its plug, use `./power off worker-0`. It also has `on` and `status`.

`run.sh` deletes the `shop-…` machines left by earlier tests, then runs `3-gate1.sh` and writes its output to `~/cluster/3.log`.

## Where things are

The numbered scripts are short lists. Each line in them loads one file, which does one job and says so in its first line.

| Folder | What is in it |
|---|---|
| `lib/` | What the scripts share: names, the virtax version, how to reach the servers and `vx`, the check of the host, and the wait for the servers |
| `steps/` | The jobs of `1-servers.sh` and `2-virtax.sh`, such as `network.sh` and `storage.sh` |
| `gate1/` | The parts of `3-gate1.sh`, one file for each of its three checks, and `app.py`, the small machine that it protects |
| `tests/` | `checks.sh` tries the checks on made-up results, such as a machine that never comes back. It needs no cluster and changes nothing. |

So when `2-virtax.sh` stops after `shared storage`, look in `steps/storage.sh`. The pieces are not made to run alone: they use what the ones before them set.

## Good to know

- `3-gate1.sh` ends without an error only if the machine answers again, with the same memory, and exactly one copy runs, on worker-1. Its last line says `GATE 1 PASSED` or `GATE 1 FAILED`.
- `2-virtax.sh` stops at a server that isn't ready, and says which one and where to look.
- Ubuntu's automatic updates are off in the three servers, so that none starts in the middle of a test.
- `3-gate1.sh` is a test script, not Lifeline. It protects one machine, and it doesn't handle a failure in the middle of a recovery.
- `dead_after` is 15 seconds on purpose. Workers report every 10 seconds, so a lower value marks healthy workers as dead.
- `./watch 10.77.0.100:30001 [history.jsonl]` shows a power cut from the outside, one line a second: whether the [demo service](../crates/kv-demo/README.md) answers, and whether it still has its memory. Start it before the power cut. We film our video with it.
- After the host was stopped, run `1-servers.sh`, then `power on` for `ctl-0`, `worker-0` and `worker-1`. In [David's tests](../results/manual-2026-12-26-lifeline/README.md), that had the cluster back in about 20 seconds.
- To move to another virtax version, build a new cluster: `power off` all three servers, rename `~/cluster` to `~/cluster-old`, then run `build.sh`. It refuses to build over a cluster of another version, because we haven't tried to upgrade one in place.
- `power` looks for the cluster in `~/cluster`. Another user, or `sudo`, has another home folder, so set `CLUSTER_DIR` for them. Without it, `power` answers `unknown`, and Lifeline then restores nothing.
- `~/cluster/virtax/.virtax-state` holds the cluster's keys. Never commit it.
