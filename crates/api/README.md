# Status API

What the control room reads (B6 in the PRD). It only reads: nothing here changes the cluster. Jason owns it.

**For now it serves sample data only.** Reading Lifeline's own state comes next.

```bash
cargo run -p resurgo-api -- --sample cut     # also: --sample stuck, --sample calm
cd web && npm run dev                        # then open http://localhost:7610
```

It listens on `127.0.0.1:7600`, where the control room's development server already looks. Use `--listen` for another address.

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
| `GET /v1/recoveries` | Every recovery, newest first, with `reason`, `may_retry`, `refused`, `called_off` and `restarted`. `result` is always `running`, `done` or `failed`. |
| `GET /v1/events` | Server-sent events, named by their kind: `snapshot_ready`, `worker_health`, `recovery_step` or `alert`. A comment every 15 s keeps quiet streams open. |

- Times are RFC 3339 in UTC, such as `2026-12-27T10:00:05.12Z`. A missing value is `null`, never left out.
- Every answer has a `Date` header, which the control room uses to compare clocks.
- Without a fresh answer to give, `/v1/status` and `/v1/recoveries` reply 503 with the reason as plain text. Each read of the source may take 1 s, and an answer older than 2 s is never served, so a source that hangs can't be shown as live. One slow read is no outage: the last answer is served while it is fresh.
- Ctrl-C or SIGTERM closes the event streams and stops the API. A second one quits at once.

## How it works

The API asks its source five times a second. Today the source is the sample. Later it will be Lifeline's saved state and virtax. Events are worked out by comparing each answer with the one before, so every source gives the same events, and none says something that `/v1/status` doesn't show. A new event reaches the stream within a second.

## Tests

`cargo test -p resurgo-api` checks the exact field names over real HTTP, the `Date` header, the 503s, events arriving within a second, and the sample's timings.

A full round of `cut` and of `stuck` was also read through the control room's own checks in `contract.ts`. Every answer and event passed.
