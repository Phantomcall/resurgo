# What snapshots cost (Q7)

Lifeline takes a snapshot of a machine every 5 seconds. That slows the service down, and here is how much. `quorum cost` measured it on `quorum-lab` on 29 December, with code `a8f60cf`. Nothing was broken, and the report skips this folder.

**At full speed, the service takes 21 to 23% fewer writes with Resurgo.** In strict mode it is far slower, because every reply waits for a snapshot.

| Clients | Case | Writes a second | Lowest to highest | Change | Usual reply | 1 in 100 is slower than |
|---|---|---|---|---|---|---|
| 8 | without Resurgo | 1,943 | 1,939 to 1,971 | | 3.9 ms | 7.2 ms |
| 8 | with Resurgo | 1,492 | 1,454 to 1,504 | **-23.2%** | 4.8 ms | 11.3 ms |
| 8 | strict mode | 21.1 | 20.5 to 21.1 | -98.9% | 374 ms | 445 ms |
| 64 | without Resurgo | 4,460 | 4,341 to 4,706 | | 13.3 ms | 27.4 ms |
| 64 | with Resurgo | 3,536 | 3,281 to 3,576 | **-20.7%** | 14.9 ms | 46.0 ms |
| 64 | strict mode | 98.1 | 91.7 to 104 | -97.8% | 644 ms | 745 ms |

Each number is the middle one of three rounds, 30 seconds each. `target/release/quorum cost --rounds 0` shows this table again from the saved files, without a cluster. The [Quorum README](../../crates/quorum/README.md#what-snapshots-cost) says how it is measured, and why.

- **The clients never pause here.** A service that isn't busy all the time notices less: it only has to wait a little longer now and then.
- **The slow host doesn't explain it.** Compared round by round, the loss is 21 to 25%. With the same number of clients, the slowest measurement without Resurgo was still much faster than the fastest one with it.
- **More clients help in strict mode.** All replies that wait for the same snapshot go out together.

## Where the lost writes go

A snapshot takes about 0.2 seconds, which is only 4% of the time. The rest of the loss comes after it. These are averages of all three rounds:

| When | 8 clients | 64 clients |
|---|---|---|
| During a snapshot, and in the half second after it | 9.3% | 11.7% |
| In the other 4.3 seconds | 14.7% | 11.4% |
| Together | 24.0% | 23.1% |

- **The service nearly stops for a moment.** In the first 0.1 seconds after a snapshot is ready, it takes 92% fewer writes with 8 clients. With 64, it takes hardly any.
- **Then it stays slower.** With 64 clients it is back at full speed after about 4 seconds. With 8 it is still about 16% slower when the next snapshot begins.
- **We don't know yet why.** It would fit that the machine has to copy data when it changes it for the first time after a snapshot. We haven't tested that.

## What this doesn't show

- **Other intervals.** With 10 seconds between snapshots, the first row should be about half as much. We can't say that about the second one. And a crash would lose up to twice as much work.
- **Other services.** This is our demo service, on a machine with 1 CPU and 512 MB, with writes of 64 bytes.
- **Lifeline without snapshots.** "With Resurgo" is both together, so its own share isn't known.
- **One longer wait.** Also without Resurgo, some clients once waited 0.3 to 0.6 seconds in each measurement. We don't know where that comes from.

## What we checked beside Quorum

- **Every number was worked out again** from the raw files, by two scripts that share no code with Quorum. They agree with all 18.
- **The service counted too.** It numbers each write itself. Its own count fits in all 18, no number is missing, and nobody else wrote.
- **The clients weren't what was slow.** Between a reply and the next write, they did nothing for less than 0.3% of the time.
- **The split was worked out in two ways,** and both give the same.
- **The check can fail.** We damaged copies in six ways, such as one missing write among 51,760 or a changed number. It noticed all six.
- **Nothing was left behind** in the cluster.

The raw call logs, `history.jsonl`, are up to 28 MB each. They aren't in git, but on our test server.
