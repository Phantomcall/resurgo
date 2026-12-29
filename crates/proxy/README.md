# Strict mode proxy

Holds every reply of the protected service until a ready snapshot covers it (B7 in the PRD). Then no client is told "saved" about a write that a power cut could still take away. Jason owns it.

```bash
cargo run --release -p resurgo-proxy -- --target 10.77.0.100:30001
```

Run it on the host, next to Lifeline, which calls it on `127.0.0.1:7700`. Set `strict = true` in `resurgo.toml`. Clients connect to port 7701 instead of the service's public port.

| Setting | Default | What it is |
|---|---|---|
| `--target` | | The service's public port. It moves with the machine in a recovery. Only `host:port`, no path. |
| `--listen` | `0.0.0.0:7701` | Where clients connect |
| `--control` | `127.0.0.1:7700` | Where Lifeline connects: `proxy` in `resurgo.toml` |
| `--service-timeout` | `10s` | How long the service may take to answer |
| `--hold-limit` | `120s` | How long a reply may wait for a snapshot before it is dropped |

## The rules

1. A request goes to the service, and its reply is held. Reads are held too, because a read could show a write that is about to be lost.
2. `POST /v1/snapshot/{n}/starting` gives the number n to every held reply that has none. Those writes were made before snapshot n began, so it covers them. A reply that arrives after this call gets no number from it, even if its request was sent earlier. A number that isn't higher than the newest since the last `recovered` is ignored: Lifeline gives up on a call after 1 s, so an old `starting` can arrive after a newer one.
3. `POST /v1/snapshot/{n}/ready` releases every reply numbered n or lower. A later snapshot covers everything an earlier one did, so a reply whose snapshot failed goes out with the next one. A reply without a number is never released.
4. `POST /v1/recovered` drops every held reply. It also answers every request still with the service at once, and drops any reply to a request sent before the call, because it may come from the old copy. The old server doesn't close its connections after a power cut, so the proxy starts again with new ones.
5. `GET /v1/waiting` answers once a reply is held that no snapshot covers yet. Lifeline then starts a snapshot at once instead of waiting 5 seconds.

What a client gets when there is no confirmation:

| Answer | When | What the client does |
|---|---|---|
| 503 | Dropped by a recovery, or no snapshot covered it within `--hold-limit` | Retry with the same seq. The write may have happened. |
| 502 | The service couldn't be reached | Retry with the same seq |
| 504 | The service didn't answer within `--service-timeout` | Retry with the same seq. The write may have happened. |

The demo service ignores a repeated client and seq, so retrying is always safe. Held replies are kept only in memory. If the proxy stops, their clients get no confirmation and retry.

## Cost

With the demo service, 8 load clients and a stand-in for Lifeline's calls with a 0.4 s snapshot: 12 writes a second and a median reply of 691 ms, against about 51,000 a second without the proxy. Each reply waits for a snapshot to begin and become ready. The real figures come from the final runs, and `resurgo-report` writes them into the [main README](../../README.md#results).

## On the cluster

David and Patrick ran it with Lifeline in strict mode on virtax 0.1.23. In 5 power cuts with 8 clients, 0 of 2,963 confirmed writes were lost, and writes were confirmed again 14.7 to 20.1 s after the cut.

Before the proxy gave up the old server's connections at `recovered`, that took 21.3 to 24.8 s.

## Tests

`cargo test -p resurgo-proxy` checks the rules on their own and over real HTTP. Each of these mistakes was put in on purpose, and a test failed every time:

- releasing a reply without a number, or with a newer number than the snapshot's;
- holding a reply to a request sent before a recovery;
- keeping held replies after a recovery;
- taking the recovery count after the service answered instead of before the request was sent;
- letting a `starting` that arrives late number newer replies;
- waiting on the old server's connections after a recovery.
