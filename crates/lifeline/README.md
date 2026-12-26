# Lifeline

Snapshots every virtax machine labelled `resurgo/protect=true`. When a worker dies, it powers that worker off, confirms it, and restores the machines on another worker with their memory. David owns it (L1 to L13 in the PRD).

```bash
export VIRTAX_API=10.77.0.10 VIRTAX_API_KEY=...
cargo build --release -p resurgo-lifeline
target/release/resurgo run                            # start Lifeline
target/release/resurgo status                         # show protected machines
target/release/resurgo restore shop [--point pnt_...]  # restore by hand
```

Settings are in `resurgo.toml`. Use `--config` for another file, and `RUST_LOG=debug` for more detail.

## Good to know

- Protected machines need names that differ. Points are found by the machine's name, because its id changes in a recovery.
- After it starts, or after it lost sight of the control server, Lifeline waits 15 seconds before it believes that a worker is dead. The worker may just not have reported yet.
- While virtax cannot be reached, a recovery waits and then carries on. While every worker looks dead, no power is cut.
- After a recovery that failed, no new snapshots are taken, because they would push out the good ones. `status` says why it failed and what to do.
- `restore` also replaces a restored copy whose label was taken off. It refuses when that copy was renamed, or when another machine has the name but not the label.
- Virtax does not say where a stopped machine last ran. So before `restore` replaces one, every worker has to be alive for `dead_after` and 2 more seconds, or be off. It cuts power only to the worker of the last recovery, and only if that one is dead. Any other dead worker has to be off already, or `restore` refuses.
- A worker that is alive again before its power was cut keeps it, also when Lifeline was restarted in between. The recovery then ends as failed with `called_off` set, and protection goes on. This does not mean that the machine is well: if the worker restarted by itself, its machines started again without their memory, and new snapshots push out the good points. Lifeline cannot tell that apart from a network that failed for a while. If Lifeline had already asked for the power to be cut, `called_off` is not set.
- Recovery ids come from the clock (`rec_` and milliseconds), so a new `state_dir` repeats none.
- `restore` on a running machine stops that copy first, then watches its worker for `dead_after` and 2 more seconds. A worker whose network was just cut still looks alive that long.
- `dead_after` is an optional setting, and has to be the same as in virtax's `cluster.toml`, or longer. Virtax does not tell its value. The default is virtax's own, 30 seconds. For the cluster from `scripts/`, `dead_after = "15s"` makes a restore by hand 15 seconds faster.
- A restore that is refused, for example for a mistyped point, changes nothing. After a recovery that failed, the good points stay.
- Points of a deleted machine with the same name are not used, unless you name one with `--point`.
- Public ports and internal names move to the new copy. Hosts and SSH gateways do not.
- The old machine's disks are kept after a recovery. Remove them by hand.
- Each recovery is one JSON file in `state_dir/recoveries`. Its first fields match `GET /v1/recoveries`.

## Strict mode (L10)

With `strict = true`, no client gets a reply before a snapshot covers it. A proxy holds the replies, and Lifeline tells it when each snapshot starts and is ready.

- Lifeline calls the proxy at `proxy`, an optional setting in `resurgo.toml`. The default is `http://127.0.0.1:7700`.
- It covers one protected machine, because the proxy's calls do not say which machine a snapshot is of. With more than one, Lifeline logs an ALERT and releases no reply.
- If the proxy does not answer within a second, snapshots continue and no reply is released.
- The newest point that released replies is saved in `state_dir/released.json`. While strict mode is on, no older point is restored. To restore one anyway, set `strict = false`. That loses confirmed writes.
- It is slow. See the measurements in [results/](../../results/manual-2026-12-26-lifeline/README.md).

## Tests

`cargo test -p resurgo-lifeline` needs no cluster and takes about a minute. One test strikes at every call that a recovery makes: it kills Lifeline, silences the control server, or brings the dead worker back. Each time, exactly one copy has to run in the end, from the right point.
