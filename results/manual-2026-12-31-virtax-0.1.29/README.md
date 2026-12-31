# Resurgo on virtax 0.1.29, 31 December 2026

Virtax 0.1.29 came out this morning. David built a new test cluster with it and ran Quorum on it, once with each fault and once in strict mode. These are **not** Resurgo's final results: they are single runs, from before the code freeze.

**All four runs passed.** Resurgo is `main` at `e943b66`, with no change (the runs name `127cb8f`, which has the same code). Two small fixes to strict mode, [#73](https://github.com/Phantomcall/resurgo/pull/73) and [#74](https://github.com/Phantomcall/resurgo/pull/74), were merged after these runs. Resurgo uses virtax's Rust SDK 0.1.23, so the SDK doesn't have to be as new as the cluster.

| Run | Fault | Service back after | Confirmed work lost | Old worker off before the new copy started |
|---|---|---|---|---|
| [`r-20261231-132316`](r-20261231-132316/summary.json) | Power cut | 1.4 s | 4.4 s | yes |
| [`r-20261231-132531`](r-20261231-132531/summary.json) | Network cut | 4.0 s | 1.8 s | yes, by 49 ms |
| [`r-20261231-132641`](r-20261231-132641/summary.json) | Paused worker program | 16.5 s | 19.2 s | yes, by 90 ms |
| [`r-20261231-132426`](r-20261231-132426/summary.json) | Power cut, strict mode | 1.3 s | none of 2,281 writes | yes |

- **It is much faster than [on 0.1.26](../manual-2026-12-29-virtax-0.1.26/README.md), and that is Resurgo's doing.** Since 30 December, Lifeline watches the servers itself and doesn't wait for virtax to call one dead. The times are like [those on 0.1.23](../manual-2026-12-30-catch-up/README.md).
- **A paused worker program still takes longer.** The server itself answers, so only virtax can say that something is wrong. Here that took 13.6 s.
- **The cluster applies [virtax's rules 16](nodes.txt)**, the newest ones.
- **The build took 6 min.** Its own test, [a power cut with the recovery done by a script](build.txt), passed too: the machine answered again after 17.8 s with the same memory.

## Do it yourself

From the root of this repository, before you build the cluster:

```bash
sed -i 's/^VER=0\.1\.23 /VER=0.1.29 /' scripts/lib/common.sh
```

Then go on with the [README](../../README.md#run-it) as usual. We didn't try to upgrade a cluster that already runs an older version.

The first four tries on this cluster broke off before any fault, because the programs had been built in another folder. They have no verdict and aren't saved here.
