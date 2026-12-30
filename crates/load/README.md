# Load clients

Write numbered records to the demo service and log every call (B4 in the PRD). Jason owns it. Quorum can run the binary, or call `resurgo_load::run` and read the `Call` type.

```bash
cargo run --release -p resurgo-load -- --target 10.77.0.100:30001 --run r-0012 --clients 8 --duration 60s --out results/r-0012/history.jsonl
```

Each line of the history is one call, in the format of section 8:

```json
{"run":"r-0012","client":"r-0012-c1","seq":42,"op":"write","start_ns":1798325468987263134,"end_ns":1798325468988620433,"result":"ok","index":981}
```

- **One write at a time per client.** A client sends seq n+1 only after seq n is confirmed. So if a write survived, all of that client's earlier ones were confirmed before it. That is what promise 2 checks.
- **A retry keeps its seq.** After a call that didn't succeed, the client waits (20 ms at first, doubling up to 500 ms) and sends the same seq again. The service ignores a repeat, so a retry can't be stored twice.
- **Every attempt is its own line.** `ok` means confirmed, with its `index`. `failed` means it certainly didn't happen: the connection was refused, or the service turned the request down with a 4xx. Everything else is `unknown`, timeouts included: the write may or may not have happened. `index` is `null` unless the result is `ok`.
- **Times** are nanoseconds since 1970 on this computer's clock, so that they line up with faults that Quorum logs on the same host.
- **Stopping**, at `--duration`, with Ctrl-C or with SIGTERM (a plain `kill`), lets each client finish the call it is making, so every call that reached the service is in the history. A second Ctrl-C or SIGTERM quits at once.
- **Strict mode** keeps a client connected during a recovery, until the new copy has caught up. Use `--timeout 60s` there, because the default is 10 s. If the proxy runs with `--hold`, add `--pause 1s`. Otherwise every client waits for the same snapshot and then writes at the same moment, just before the next one, and a proxy that releases replies too early goes unnoticed.
- **Client names include the run's id**, such as `r-0012-c1`. The service ignores a repeated client and seq, so without the id a second run on the same service would have its writes confirmed but not stored. Without `--run`, the id comes from the clock, such as `r-20261227-101500`.
- New lines are added at the end of `--out`. Give each load process of the same run its own `--prefix`.
