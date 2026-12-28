# Snapshots fill the shared storage, 28 December 2026

How much of virtax's storage pool the snapshots take, and what happens when it is full. On real virtax 0.1.23, with `main` at `da80361`, `crates/kv-demo` and 8 load clients with `--pause 1s`. These are **not** Resurgo's final results: Quorum did not run them.

## What a snapshot takes

| | Snapshots a minute | Of the pool, for each | Of the host's real disk, for each |
|---|---|---|---|
| Normal mode, 90 s | 12 | 165 to 267 MiB | 13 MiB |
| Strict mode, 4 minutes | 131 | **128 MiB** | **15 MiB** |

Strict mode takes a snapshot whenever a reply waits, so it fills the pool with 16 GiB a minute. Normal mode was only measured for 90 s, and its number was still falling: 165 MiB in the last 30 s. At 128 MiB, it would be 1.5 GiB a minute.

Lifeline keeps the 3 newest snapshots and removes the others, but virtax only frees this room once the machine's disks are removed ([virtax issue #1936](https://github.com/boxd-sh/virtax/issues/1936)). Then the pool is free again within a second.

The host's real disk doesn't get its room back. Virtax's source says that pools like ours "keep their bytes in place, and are never told", so freed room is only written over later. After the clean-up, the pool file still took 11.1 GiB.

## What happens when it is full

Four other machines with 8 disks each filled the pool of 200 GiB in under two minutes (`full-003626`).

- **It was full at 104 GiB.** Virtax kept 50 GiB for new disks, and 64 GiB belonged to the other worker.
- **The protected machine froze.** No write and none of about 225 reads was answered, but `vx machine list` still said `running`.
- **Lifeline can't tell.** After 57 s, `resurgo status` said `protected`, with the last snapshot `late`. The log had one ALERT: "still trying to wait for the point: no answer in time".
- **`resurgo restore` failed** after a minute, because virtax could not stop the frozen machine.
- **Cutting the worker's power helped.** Lifeline brought the machine back on the other worker, and writes were confirmed again after 18 s (`full-003626/power-cut`).

So with the old pool of 200 GiB, one machine would freeze after about 6 minutes in strict mode, and after about an hour in normal mode. That is worked out from the numbers above.

## A pool of 2 TiB

`scripts/` now makes the pool 2 TiB. Virtax keeps 102 GiB of it for new disks. The strict mode row above was measured on it, and it would be full after about 2 hours. We have not filled it.

Two power cuts in strict mode passed on it, 12 of 12 checks (`power-cuts-005257`): 0 of 767 confirmed writes lost, confirmed again after 18.9 and 20.0 s.

The host's real disk is the next limit: 2 GB a minute in strict mode.

## Files

`rates/*.jsonl` has one line for every 2 s: what the pool and the host's disk held, and how many snapshots there had been. `python3 tests/curve.py rates/strict-2t.jsonl` works out the numbers. `tests/pool.py` and `tests/stack.py` need the other files from the [first tests](../manual-2026-12-26-lifeline/tests/) and `tests.py` from [gate 4](../manual-2026-12-27-gate-4/tests/tests-proxy.py).

The last part of `pool.py fill`, removing the other machines, was stopped by hand to try the power cut instead.
