# Strict mode proxy

Keeps strict mode's promise: no write that a client was told is saved is ever lost, even when the server dies a moment later (B7 in the PRD). It sits between the clients and the protected service, and doesn't run on a server that may die. Jason owns it.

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
| `--patience` | `120s` | How long a client may wait for its answer. Longer than a recovery. |
| `--hold` | off | Hold each reply until a snapshot covers it, instead of catching up. [When you need that](#when-to-use---hold). |

## How it catches up

A snapshot is always a few seconds old. The proxy remembers every write since the last few of them. When a new copy starts from a snapshot, the proxy tells it all of those writes again, in the same order. So clients get their answers at once, and still nothing is lost.

1. **Remembered first.** A write is noted before the service gets it. So whatever a client was told is in the log.
2. **One at a time.** The next write goes out once the last one is answered. So there is only one order that the service can have seen, and it is the log's. Reads (`GET`, `HEAD`, `OPTIONS`, `TRACE`) change nothing and go side by side.
3. **A snapshot falls between two writes.** While one is taken, no write is under way. So each write is either wholly in the snapshot or wholly after it, and none is carried out twice.
4. **Nobody reaches the new copy before it has caught up.** Lifeline says so before it moves the public port.
5. **Every answer is compared.** The new copy has to say what the old one said. If it doesn't, Lifeline raises an alert and says how many answers differ.

A client whose request was under way when the server died keeps its connection, and gets the new copy's answer.

The log is only in memory, and never larger than 256 MiB for one snapshot. After 2,000 writes, or half of that size, it asks Lifeline for the next snapshot early. If the proxy itself is started again, it lets nothing through before the next snapshot is ready.

While the service can't be reached, its last write never ends, so no new snapshot counts. Lifeline then keeps the last one that did, and [still recovers if the server dies too](../../results/manual-2026-12-31-service-down/README.md).

## When to use `--hold`

Catching up needs a service that gives the same answers to the same writes. It must not put the time or a random number in an answer, and must not change by itself. If yours does, the proxy notices at the first recovery, but by then some clients know something that isn't true.

With `--hold`, the proxy holds every reply, reads included, until a snapshot that covers it is ready. That works for any HTTP service and is slow: each reply waits for about half a second. After a recovery, it drops the replies that no snapshot covered, and those clients try again.

## What Lifeline calls

| Call | When | What the proxy does |
|---|---|---|
| `GET /v1/waiting` | All the time | Answers once the next snapshot shouldn't wait for its turn |
| `POST /v1/snapshot/{n}/starting` | Before snapshot n | Lets no new write out, and answers once the last one is answered |
| `POST /v1/snapshot/{n}/ready` | Once it is in shared storage | Lets writes out again, and forgets what no snapshot needs any more |
| `POST /v1/snapshot/{n}/failed` | If it never will be | Lets writes out again |
| `GET /v1/covered` | Before it picks a snapshot | Lists the snapshots that a new copy can catch up from. `null` with `--hold`. |
| `POST /v1/recovering/{copy}` | Before the public port moves | Lets nobody reach the service |
| `POST /v1/recovered/{copy}/{n}` | Once the port has moved | Tells the new copy everything after snapshot n again. Then it answers with `{"writes": …, "differed": …}` and lets everybody in. |
| `POST /v1/recovered` | When Lifeline has started | Only with `--hold`: drops what it holds, because another copy may have taken over |

`starting` never waits longer than 15 seconds for a slow write or a slow snapshot. Such a snapshot doesn't count. Each call can be repeated: a copy that has caught up isn't told anything twice. A call for a copy that was replaced since comes too late, and changes nothing: `recovered` is then answered with 409.

If the service takes longer than `--service-timeout` for a write, the proxy sends the next one. The service may then carry them out in the other order. After a recovery, the new copy hears them in the proxy's order, so a confirmed write can have another place than its client was told. It isn't lost, and Lifeline raises an alert.

If the new copy breaks a connection off while it catches up, or takes longer than `--service-timeout`, nobody can say whether it carried that write out. The proxy doesn't ask twice, because that could do it twice. It counts the write as answered in another way, so Lifeline raises an alert.

A client gets one of these when there is no confirmation. In each case the write may have happened, so it should send the same request again, with the same number:

| Answer | When |
|---|---|
| 502 | The service couldn't be reached, or broke the connection off |
| 503 | It took longer than `--patience`. With `--hold`, also: dropped by a recovery |
| 504 | The service didn't answer within `--service-timeout` |

## Cost

Measured on 30 December on a laptop, with the demo service, clients that never pause, and a stand-in for the snapshots that takes 0.2 s:

| Clients | Way | Writes a second | A client waits (median) | Longest |
|---|---|---|---|---|
| 8 | no proxy | 41,634 | 0.2 ms | 72 ms |
| 8 | catching up | 3,673 | 1.3 ms | 195 ms |
| 8 | `--hold` | 18 | 438 ms | 440 ms |
| 100 | catching up | 3,669 | 17 ms | 227 ms |
| 100 | `--hold` | 227 | 439 ms | 444 ms |

On the test cluster, the service needs about 2.5 ms for each write, because it has to be on disk first. That is the limit: [378 writes a second with 8 clients, and 374 with 64](../../results/manual-snapshot-cost/README.md).

On the laptop, a new copy heard 5,924 writes again in 0.44 s, and gave the same answer to each. The longest waits are writes that came during a snapshot.

On the test cluster, a new copy needs longer, because its memory and disk are only loaded when it uses them. In ten recoveries on 30 December, 80 to 508 writes took 0.5 to 1.9 s. Clients wait that much longer after a recovery, so a service that writes without a pause is back later than one with some room.

## Tests

`cargo test -p resurgo-proxy` plays both ways over real HTTP. The largest test tells 60 random stories: five clients write and read while servers die during writes, during snapshots, and while a new copy is still catching up. The service's answers depend on every write before them, so a write that is lost, repeated or out of place shows at once.

A second test tells 24 harsher stories. Calls from Lifeline arrive late, twice, or for a copy that was replaced since. The log is nearly full, clients hang up in the middle, and the service breaks connections off. On 31 December we ran 810 of them, with 426,000 writes told again and 270,000 late calls. No confirmed write was lost or carried out twice.

We put these mistakes in on purpose, and a test failed every time:

- **Catching up:** letting writes go on during a snapshot; noting a write only once it is answered; letting reads reach a copy that hasn't caught up; keeping the write under way for the old copy when a new one takes over; marking a snapshot while a write is under way; catching up twice; letting a late call for an older copy take over again; letting an older `starting` through; forgetting too much; and forgetting anything while a copy catches up.
- **Holding:** releasing a reply without a number, or with a newer number than the snapshot's; holding a reply to a request sent before a recovery; keeping held replies after a recovery; counting the recovery after the service answered instead of before the request was sent; letting a `starting` that arrives late number newer replies; and waiting on the old server's connections after a recovery.
