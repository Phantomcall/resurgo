# The service is down, and then its server dies too, 31 December 2026

We found this case when we reviewed strict mode before the code freeze. It was a bug, and it is fixed.

In strict mode, a snapshot only counts if no write is under way while it is taken. When the service inside a machine can't be reached, its last write never ends, so no new snapshot counts. Lifeline kept the three newest snapshots, whether they counted or not. So after about 30 seconds, the last one that counted was gone. If the server died then, Lifeline refused to recover, because confirmed writes could have been lost. Nothing was lost, but the service stayed down until a person stepped in.

Now Lifeline never removes the newest snapshot that counts.

We tried both on a cluster with virtax 0.1.23. Eight clients write through the strict proxy. After 14 seconds, the machine's network is taken down from inside, so the machine runs on but nobody reaches its service. After 50 more seconds, the power of its server is cut. All times are in UTC.

| | Before the fix | With the fix |
|---|---|---|
| After the power cut | [Not restored](before.txt), and a person has to act | [Back after 1.3 s](after.txt) |
| Confirmed writes lost | Unknown while the service is down | none of 761 |
| What Lifeline did | [log](before-lifeline.log) | [log](after-lifeline.log) |

The recovery also ended the first problem: the new copy comes from a snapshot in which the network still worked. Then it heard the 34 later writes again.

A test does the same without a cluster: `cargo test -p resurgo-lifeline snapshots_that_do_not_count`.
