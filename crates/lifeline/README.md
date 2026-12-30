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

`status` lists the machines, then what is wrong and what to do about it:

```text
MACHINE  WORKER    STATE      LAST SNAPSHOT
cart     worker-0  protected  2 s ago        pnt_9216323d979ab255d466
shop     worker-1  failed     47 s ago       pnt_133cd99af4f2ea9add2b

shop was not restored
  Why:  cannot confirm that worker-1 is off, so nothing was restored:
        `echo cannot; exit 1` failed (exit status: 1)
  Next: fix the power control of worker-1, then run `resurgo restore shop`
```

It fits in 80 columns, and says the same without colour. Set `NO_COLOR=1` to turn colour off. A snapshot is called late once it is 30 seconds older than it should be, which usually means that `resurgo run` is not running. Every error comes with a `Next:` line on stderr, and exit code 1.

## Good to know

- Protected machines need names that differ. Points are found by the machine's name, because its id changes in a recovery. Machines that share a name are not protected, and `status` says so.
- If a worker's protected machines would not all fit on the other healthy workers, the log warns and `status` shows which would not come back. Snapshots go on. The warning also comes when there is no other healthy worker, so expect it after a recovery on two workers, until the dead one is back.
  - With three or more workers, a machine can still stay behind without a warning. The check places the largest machine first, but recoveries start in any order, so a smaller machine can take the only worker that had room for a larger one.
- **Lifeline watches the workers itself.** Virtax needs 8 to 15 seconds to call a worker dead. Lifeline connects to port 9 of each worker (`watch_port`) five times a second. Nothing listens there, so the worker's kernel refuses at once, and that is an answer. It can't be port 22: newer SSH servers take so many connections without a login for an attack, and lock the host out. If a firewall swallows the question from the start, the log says so after 20 seconds, and then only virtax's word counts.
  - After half a second of silence, it asks the power switch. If that says `off`, there is no doubt, and the recovery starts at once. After 10 seconds, it only asks every 5 seconds.
  - After `silent_after` (3 seconds by default, 1 at least), it treats the worker as dead: it cuts the power, makes sure of that, and only then restores.
  - Just before that, it also asks once on port 22. If the worker answers there, somebody has probably changed its firewall. The worker then keeps its power, the log says so, and only virtax's word counts for it until `watch_port` answers again. A firewall that closes both ports at once looks like a dead worker, so let one of them through.
  - Silence only counts for a worker that has answered before, and only while another worker answers. If all are silent, the fault is Lifeline's own network, and nobody's power is cut. If they come back one by one, a worker that is more than `silent_after` later than the first one loses its power.
  - A worker that restarts is silent for longer than that. So its machines are restored elsewhere with their memory, and its power stays off until you turn it on. [We tried it twice](../../results/manual-2026-12-30-catch-up/README.md#a-server-that-is-on-again-after-a-moment).
  - If a worker answers but virtax calls it dead, because only virtax's program there has stopped, Lifeline goes by virtax.
- After it starts, or after it lost sight of the control server, Lifeline waits 15 seconds before it believes virtax that a worker is dead. The worker may just not have reported yet. What Lifeline sees itself needs no such wait.
- While virtax cannot be reached, a recovery waits and then carries on. While every worker looks dead, no power is cut.
- After a recovery that failed, no new snapshots are taken, because they would push out the good ones. `status` says why it failed and what to do.
- `restore` also replaces a restored copy whose label was taken off. It refuses when that copy was renamed, or when another machine has the name but not the label.
- Virtax does not say where a stopped machine last ran. So before `restore` replaces one, every worker has to be alive for `dead_after` and 2 more seconds, or be off. It cuts power only to the worker of the last recovery, and only if that one is dead. Any other dead worker has to be off already, or `restore` refuses.
- A worker that is alive again before its power was cut keeps it, also when Lifeline was restarted in between. The recovery then ends as failed with `called_off` set, and protection goes on. At that moment, Lifeline cannot tell a network that failed for a while from a worker that restarted, so the machine may have lost its memory. The next snapshot shows it, see below. If Lifeline had already asked for the power to be cut, `called_off` is not set.
- A worker can restart while Lifeline isn't running, and faster than virtax notices. Its machines then start again without their memory, and virtax reports nothing. So after every snapshot, Lifeline reads the machine's boot id (`/proc/sys/kernel/random/boot_id`), before it removes an older point or releases a reply. A restored machine still has its old boot id. If it has changed:
  - An alert appears, and `status` shows the machine as failed. The recovery it saves has `restarted` set, and its `point` is the last good one.
  - The good points stay, and there are no new ones until you decide. In strict mode, no reply goes out until then.
  - `resurgo restore <machine>` goes back to the last good point, without what the machine did since. To go on without the old memory, take the label off, and put it back 5 seconds later.
  - If the worker dies meanwhile, the machine is recovered from the last good point as usual.
  - This also covers a restart during a recovery or right after it. The recovery then still ends as `done`, and the first snapshot raises the alert.
- A machine that you stop and start with virtax is not reported, and its new snapshots replace the old ones. If virtax cannot look inside a machine, a restart goes unnoticed, and the log says so once.
- Recovery ids come from the clock (`rec_` and milliseconds), so a new `state_dir` repeats none.
- `restore` on a running machine stops that copy first, then watches its worker for `dead_after` and 2 more seconds. A worker whose network was just cut still looks alive that long.
- `dead_after` is an optional setting, and has to be the same as in virtax's `cluster.toml`, or longer. Virtax does not tell its value. The default is virtax's own, 30 seconds. For the cluster from `scripts/`, `dead_after = "15s"` makes a restore by hand 15 seconds faster.
- A restore that is refused, for example for a mistyped point, changes nothing. After a recovery that failed, the good points stay.
- Points of a deleted machine with the same name are not used, unless you name one with `--point`.
- Public ports and internal names move to the new copy. Hosts and SSH gateways do not.
- The old machine's disks are kept after a recovery. Remove them by hand.
- Each recovery is one JSON file in `state_dir/recoveries`. Its first fields match `GET /v1/recoveries`.

## Strict mode (L10)

With `strict = true`, no confirmed write is ever lost. [A proxy](../proxy/README.md) remembers every write since the last few snapshots, and tells a new copy all of them again. Lifeline tells the proxy when each snapshot starts and is ready, and when another copy takes over.

- Lifeline calls the proxy at `proxy`, an optional setting in `resurgo.toml`. The default is `http://127.0.0.1:7700`.
- It covers one protected machine, because the proxy's calls do not say which machine a snapshot is of. With more than one, Lifeline logs an ALERT and tells the proxy of no snapshot, and `status` says so first.
- Each snapshot has a number, which is also in the point's label `resurgo/snapshot`. Only a point that the proxy can catch up from is restored. If there is none, for example because the proxy was started again, the recovery stops with an alert, because going on would lose confirmed writes.
- The recovery is `done` once the new copy has caught up. `heard` in its record says how many writes it was told again, and how many it answered differently. If any did, there is an ALERT: the service does not give the same answers to the same writes, so it needs the proxy's `--hold`.
- If the proxy does not answer within 5 seconds, snapshots continue, but none counts for strict mode.
- With `--hold`, the newest point that released replies is saved in `state_dir/released.json`, and no older point is restored.
- `resurgo restore --point` goes back to an older moment on purpose. What came after it is then not told again.

## Tests

`cargo test -p resurgo-lifeline` needs no cluster and takes about a minute. One test strikes at every call that a recovery makes: it kills Lifeline, silences the control server, or brings the dead worker back. Each time, exactly one copy has to run in the end, from the right point.
