# Resurgo on virtax 0.1.26, 29 December 2026

Resurgo is built and tested on virtax 0.1.23. Virtax has released 0.1.24, 0.1.25 and 0.1.26 since. So Patrick built a second test cluster with the newest one and ran Quorum on it, once with each fault and once in strict mode. These are **not** Resurgo's final results: they are single runs, from before the code freeze.

**All four runs passed.** We only changed the version number, and no other line of our code.

| Run | Fault | Service back after | Confirmed work lost | Old worker off before the new copy started |
|---|---|---|---|---|
| [`r-20261229-104546`](r-20261229-104546/summary.json) | Power cut | 12.2 s | 1.9 s | yes |
| [`r-20261229-104706`](r-20261229-104706/summary.json) | Network cut | 19.0 s | 1.2 s | yes, by 91 ms |
| [`r-20261229-104826`](r-20261229-104826/summary.json) | Paused worker program | 14.4 s | 13.6 s | yes, by 73 ms |
| [`r-20261229-104945`](r-20261229-104945/summary.json) | Power cut, strict mode | 9.2 s | none | yes |

In the network cut, virtax took 15.9 s to call the worker dead. One run is too few to say whether 0.1.26 is slower at that.

The build's own test, [a power cut with the recovery done by a script](build.txt), passed too: the machine answered again after 17.1 s with the same memory. All 383 Rust tests pass with the SDK of 0.1.26.

## Why we tried it

- Since 0.1.25, virtax refuses to make a machine from a point that is "in doubt". Resurgo makes one from a dead worker's last point, so that could have stopped every recovery. It didn't.
- That rule only holds once the cluster applies virtax's rules 13 or later. [Ours applied rules 14](nodes.txt).
- None of the three releases recovers machines by itself. Virtax's [page about failed workers](https://docs.virtax.dev/setup/worker-failure.md) still said on 29 December that a dead worker's machines "can't be started on another worker".

## Do it yourself

From the root of this repository, before you build the cluster:

```bash
sed -i 's/=0\.1\.23/=0.1.26/' crates/lifeline/Cargo.toml crates/api/Cargo.toml
sed -i 's/^VER=0\.1\.23 /VER=0.1.26 /' scripts/lib/common.sh
cargo update -p virtax --precise 0.1.26
```

Then go on with the [README](../../README.md#run-it) as usual. We didn't try to upgrade a cluster that already runs 0.1.23.

The build took 9 min 23 s, three minutes more than [the last one with 0.1.23](../manual-2026-12-28-build/README.md). The servers' first start took that much longer, because worker-1 downloaded Ubuntu's packages slowly.
