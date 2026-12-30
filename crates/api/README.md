# Status API

What the control room reads (B6 in the PRD). It only reads: nothing here changes the cluster. Jason owns it.

## Live

Run it on the host, next to Lifeline, with the same settings file and the same virtax variables as `resurgo status`:

```bash
cargo run --release -p resurgo-api -- --config resurgo.toml
```

It listens on `status_listen` from `resurgo.toml`, `127.0.0.1:7600` by default. Use `--listen` for another address. Open the control room through an SSH tunnel: `ssh -L 7600:127.0.0.1:7600 <host>`.

**Run only one status API for each cluster.** Its check connects to each worker's SSH port once a second without logging in. With two APIs running, the workers' SSH server began refusing logins from the host for 15 to 25 s at a time. Anything else that checks port 22 often, such as a test, has the same effect.

| Field | Where it comes from |
|---|---|
| Machines with the label, and recoveries | Lifeline's own `Status::read`, the same as `resurgo status`, so the two never disagree |
| Machines without the label | virtax's list, as `unprotected` |
| `strict` | `strict = true` in `resurgo.toml`, and exactly one machine with the label, as Lifeline decides it |
| `warning` | What `resurgo status` says is wrong, then what to do. If a machine has two problems, both are in it |
| A worker's `health` | virtax. It needs 7 to 15 seconds to notice that a server is gone. |
| A worker's `power` | The `status` command in `resurgo.toml`, run once a second in its own task. `unknown` until it answers. |
| A worker's `last_heard_at` | Resurgo's own check, once a second: a TCP connection to the worker's address from virtax, on port 22 (`--check-port`). A server that is gone stops answering at once. One whose virtax program hangs still answers. A refused connection counts as no answer, so a firewall that refuses connections can't look like a healthy server. |

On the test cluster (virtax 0.1.23, 28 December, with 8 clients writing), Patrick ran one real power cut in each mode with the control room open:

| | Normal | Strict |
|---|---|---|
| The control room says worker-0 has stopped answering | about 5 s after the cut | about 4 s |
| virtax calls worker-0 dead | 14.3 s | 12.7 s |
| shop answers again on worker-1, with its memory | 17.2 s | 15.4 s |

All 602 answers of the API during the two runs were a 200. With virtax cut off from the API, it answered 503 with "virtax gives no answer in time. Check that its control server runs", and answered again a second after virtax was back.

## Sample data

For building the control room without a cluster:

```bash
cargo run -p resurgo-api -- --sample cut     # also: --sample stuck, --sample calm
cd web && npm run dev                        # then open http://localhost:7610
```

It listens on `127.0.0.1:7600`, where the control room's development server already looks.

| Scene | What happens, every 40 seconds |
|---|---|
| `cut` | worker-0 loses power 6 s in. Lifeline brings shop back on worker-1 with the real step times of run `cut-085751` (26 December). |
| `stuck` | The same power cut, but the power-off can't be confirmed. After 14 s the recovery fails with a reason, and nothing is restored. Lifeline really tries for 30 s. |
| `calm` | Nothing goes wrong. |

In every scene, `ledger` on worker-1 is in strict mode and `scratch` on worker-0 isn't protected.

## Calls

The shapes are in section 8 of the PRD and in [`web/src/live/contract.ts`](../../web/src/live/contract.ts), which also checks them.

| Call | Answer |
|---|---|
| `GET /v1/status` | `{"machines": [...], "workers": [...]}`. A machine's `worker` is `null` while it is on no server, as between its old copy and its new one. Each worker has `last_heard_at`: when it last answered Resurgo's own check. |
| `GET /v1/recoveries` | Every recovery, newest first, with `reason`, `may_retry`, `refused`, `called_off`, `restarted` and `heard` (strict mode: how many writes the new copy was told again). `result` is always `running`, `done` or `failed`. |
| `GET /v1/events` | Server-sent events, named by their kind: `snapshot_ready`, `worker_health`, `recovery_step` or `alert`. A comment every 15 s keeps quiet streams open. |

- Times are RFC 3339 in UTC, such as `2026-12-27T10:00:05.12Z`. A missing value is `null`, never left out.
- Every answer has a `Date` header, which the control room uses to compare clocks.
- Without a fresh answer to give, `/v1/status` and `/v1/recoveries` reply 503 with the reason as plain text. Each read of the source may take 1 s, and an answer older than 2 s is never served, so a source that hangs can't be shown as live. One slow read is no outage: the last answer is served while it is fresh.
- Ctrl-C or SIGTERM closes the event streams and stops the API. A second one quits at once.

## How it works

The API asks its source five times a second: the sample, or Lifeline's state and virtax. Events are worked out by comparing each answer with the one before, so every source gives the same events, and none says something that `/v1/status` doesn't show. A new event reaches the stream within a second.

## Tests

`cargo test -p resurgo-api` checks the live source against a stand-in for virtax and a real Lifeline journal, and the exact field names over real HTTP, the `Date` header, the 503s, events arriving within a second, and the sample's timings.

A full round of `cut` and of `stuck` was also read through the control room's own checks in `contract.ts`. Every answer and event passed.
