# Demo service

The machine that Resurgo protects in every test (B1 to B3 in the PRD). Jason owns it.

| Call | Answer |
|---|---|
| `POST /write {"client":"c1","seq":42,"value":"…"}` | `{"index":981}`, once the write is on disk |
| `GET /log?from=0` | `[{"index","client","seq","value"}, …]`. Add `&limit=N` for at most N. |
| `GET /memory` | `{"counter":5310,"started_at":"…"}` |
| `GET /health` | 200 while writes are taken, 503 after the disk failed |

- **A repeat is stored once.** The same client and seq answers the first index again, even with another value.
- **Each write is synced to disk before its answer.** Writes that arrive together share one sync.
- **The counter lives only in memory** and goes up every 100 ms. A normal restart sets it back to 0 and gives a new `started_at`. A machine that Resurgo restores carries on from the snapshot's value with the same `started_at`.
- The writes are in `writes.jsonl` in the data folder. If a crash cut the last line off before its newline, that line is removed at start: nobody was told it was saved. Any other damage stops the service with a message, a damaged last line with its newline included, because that write was confirmed.
- Only one copy of the service can use a data folder. A second one is refused while the first runs.
- If the disk fails, the service refuses every write after that with a 500, and `/health` answers 503. Restart it.

```bash
cargo run --release -p resurgo-kv-demo -- --listen 127.0.0.1:8080 --data /tmp/kv
```

`--listen` and `--data` can also be set with `KV_DEMO_LISTEN` and `KV_DEMO_DATA`. The defaults are `0.0.0.0:8080` and `/var/lib/kv-demo`.

## As a virtax machine

The [`Dockerfile`](Dockerfile) builds a small Alpine image, and GitHub publishes it from `main` as `ghcr.io/phantomcall/resurgo-kv-demo`. On the host of the test cluster, after the `export` line in the [main README](../../README.md#protect-a-machine):

```bash
RANGE=$(vx range list --json | jq -r '.ranges[]|select(.use=="ports").name' | head -1)
NET=$(vx network create --name shop --json | jq -r .id)
BOOT=$(vx disk from-image ghcr.io/phantomcall/resurgo-kv-demo:latest --name shop-boot --json | jq -r .id); vx disk wait $BOOT
M=$(vx machine create $BOOT --name shop --cpus 1 --memory 512M --net eth0=$NET --wait --json | jq -r .id)
vx port allocate $RANGE tcp --to $M:eth0:8080 --name shop    # prints the address
vx machine update $M --label resurgo/protect=true            # Lifeline takes over from here
```

For an exact version, use a commit's full id as the tag instead of `latest`.

Don't put a command after `--`. The image already starts `kv-demo`, so virtax would pass it on as an argument, and the machine would stop with code 2.

Tried on 27 December on virtax 0.1.23, with the image built from this Dockerfile on the host. After a power cut, the machine answered again after 11.3 s with both of its writes and the same `started_at`.
