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

- It has only run against the fake cluster in `src/fake.rs` so far, not against virtax.
- Protected machines need names that differ. Points are found by the machine's name, because its id changes in a recovery.
- After it starts, or after it lost sight of the control server, Lifeline waits 15 seconds before it believes that a worker is dead. The worker may just not have reported yet.
- While virtax cannot be reached, a recovery waits and then carries on. While every worker looks dead, no power is cut.
- After a recovery that failed, no new snapshots are taken, because they would push out the good ones. `status` says why it failed and what to do.
- `restore` on a running machine stops that copy first, then watches its worker for 17 seconds. A worker whose network was just cut still looks alive for up to 15 seconds.
- Public ports and internal names move to the new copy. Hosts and SSH gateways do not.
- The old machine's disks are kept after a recovery. Remove them by hand.
- Each recovery is one JSON file in `state_dir/recoveries`. Its first fields match `GET /v1/recoveries`.
- Strict mode (L10) is not built yet, so `run` refuses `strict = true`.

## Tests

`cargo test -p resurgo-lifeline` needs no cluster and takes about 30 seconds. One test strikes at every call that a recovery makes: it kills Lifeline, silences the control server, or brings the dead worker back. Each time, exactly one copy has to run in the end, from the right point.
