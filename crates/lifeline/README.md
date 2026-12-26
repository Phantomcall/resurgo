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
- `restore` on a running machine stops that copy first, then watches its worker for 17 seconds. A worker whose network was just cut still looks alive for up to 15 seconds.
- After it starts, or after the control server was away, Lifeline waits 15 seconds before it believes that a worker is dead.
- A recovery that failed is not tried again by itself. `status` says why, and `restore` tries again.
- The old machine's disks are kept after a recovery. Remove them by hand.
- Each recovery is one JSON file in `state_dir/recoveries`. Its first fields match `GET /v1/recoveries`.
- Strict mode (L10) is not built yet, so `run` refuses `strict = true`.

## Tests

`cargo test -p resurgo-lifeline` needs no cluster. `src/fake.rs` stands in for virtax and the power control. One test kills Lifeline at every call it makes during a recovery, and checks that exactly one copy runs in the end.
