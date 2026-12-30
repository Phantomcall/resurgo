# What snapshots cost (Q7)

Lifeline takes a snapshot of a machine every 5 seconds. That slows the service down, and here is how much. `quorum cost` measured it twice on `quorum-lab`: on 29 December with code `a8f60cf`, and on 30 December with `b37f0ef`, which has the new strict mode. Nothing was broken, and the report skips this folder.

**At full speed, a new service takes 21 to 24% fewer writes with Resurgo, measured over 30 seconds.** The loss grows as the service holds more: in a longer test, with snapshots alone, it was 44%. [Why](#why-it-stays-slower-and-why-the-loss-grows) is below.

**Strict mode stops at about 370 writes a second.** That is 18 times as many as its first version made with 8 clients, and 4 times as many with 64. But it is still 81 to 92% fewer than without Resurgo.

## With the new strict mode, 30 December

| Clients | Case | Writes a second | Lowest to highest | Change | Usual reply | 1 in 100 is slower than |
|---|---|---|---|---|---|---|
| 8 | without Resurgo | 1,947 | 1,811 to 1,955 | | 3.9 ms | 7.2 ms |
| 8 | with Resurgo | 1,488 | 1,430 to 1,512 | **-23.6%** | 4.8 ms | 11.3 ms |
| 8 | strict mode | 378 | 367 to 387 | **-80.6%** | 19.4 ms | 31.8 ms |
| 64 | without Resurgo | 4,480 | 4,450 to 4,862 | | 13.3 ms | 27.4 ms |
| 64 | with Resurgo | 3,462 | 3,261 to 3,842 | **-22.7%** | 15.4 ms | 46.6 ms |
| 64 | strict mode | 374 | 361 to 377 | **-91.7%** | 158 ms | 545 ms |

Each number is the middle one of three rounds, 30 seconds each. `target/release/quorum cost --rounds 0` shows this table again from the saved files, without a cluster. The [Quorum README](../../crates/quorum/README.md#what-snapshots-cost) says how it is measured, and why.

- **The clients never pause here.** A service that isn't busy all the time notices less: it only has to wait a little longer now and then.
- **The slow host doesn't explain it.** With the same number of clients, the slowest measurement without Resurgo was still much faster than the fastest one with it, on both days.
- **Some waits aren't ours.** Also without Resurgo, all clients once waited 0.3 to 0.6 seconds in each measurement. It always came after about 57,344 or 114,688 writes, which is when the service's table is full and doubles its size.
- **More clients don't help in strict mode.** The proxy sends one write after the other, so that a new copy can hear them again in the same order. The service answers once a write is on disk, so each takes about 2.5 ms, and the others wait. Without the proxy, many writes go to the disk together.
- **Clients that pause hardly notice.** In [eight strict runs of the same day](../manual-2026-12-30-catch-up/README.md), 24 clients waited up to a second between writes, and a reply usually took 4 to 7 ms.

## With the first strict mode, 29 December

This strict mode held each reply until a snapshot covered it. It is now the proxy's [`--hold`](../../crates/proxy/README.md#when-to-use---hold).

| Clients | Case | Writes a second | Lowest to highest | Change | Usual reply | 1 in 100 is slower than |
|---|---|---|---|---|---|---|
| 8 | without Resurgo | 1,943 | 1,939 to 1,971 | | 3.9 ms | 7.2 ms |
| 8 | with Resurgo | 1,492 | 1,454 to 1,504 | **-23.2%** | 4.8 ms | 11.3 ms |
| 8 | strict mode | 21.1 | 20.5 to 21.1 | -98.9% | 374 ms | 445 ms |
| 64 | without Resurgo | 4,460 | 4,341 to 4,706 | | 13.3 ms | 27.4 ms |
| 64 | with Resurgo | 3,536 | 3,281 to 3,576 | **-20.7%** | 14.9 ms | 46.0 ms |
| 64 | strict mode | 98.1 | 91.7 to 104 | -97.8% | 644 ms | 745 ms |

There, more clients did help: all replies that waited for the same snapshot went out together. The two parts below are about these measurements too.

## Where the lost writes go

A snapshot takes about 0.2 seconds, which is only 4% of the time. The rest of the loss comes after it. These are averages of all three rounds:

| When | 8 clients | 64 clients |
|---|---|---|
| During a snapshot, and in the half second after it | 9.3% | 11.7% |
| In the other 4.3 seconds | 14.7% | 11.4% |
| Together | 24.0% | 23.1% |

- **The service nearly stops for a moment.** In the first 0.1 seconds after a snapshot is ready, it takes 92% fewer writes with 8 clients. With 64, it takes hardly any.
- **Then it stays slower.** With 64 clients it is back at full speed after about 4 seconds. With 8 it is still about 16% slower when the next snapshot begins.

## Why it stays slower, and why the loss grows

We tested this later the same evening, with single snapshots at known times and without Lifeline.

- **The first change to a piece of memory is slow after a snapshot.** For one page of 4 KB, it takes about 0.22 ms instead of 0.001 ms. After that, the same page is fast again. A copy of only the disk had no lasting effect, so the memory is the reason.
- **So the loss depends on how much memory the service touches.** Ours looks up every write in a table that holds all earlier ones, and that is spread over more and more pages. One snapshot cost 16% in the next 5 seconds when the service held 22,000 writes, and 36% when it held 99,000. In a program whose memory didn't grow, the second snapshot cost the same as the first.
- **The 18 measurements show it too.** This is the loss in each quarter of their 35 seconds, warm-up included. With 64 clients it is less clear:

| Clients | First quarter | Second | Third | Last |
|---|---|---|---|---|
| 8 | 9% | 17% | 29% | 32% |
| 64 | 18% | 17% | 27% | 21% |

**Snapshots half as often hardly help.** We ran one service for more than 4 minutes, and changed the time between its snapshots on the way:

| Clients | Without snapshots | Every 5 seconds | Every 10 seconds |
|---|---|---|---|
| 8 | 2,183 | 1,212 (-44%) | 1,294 (-41%) |
| 64 | 4,973 | 2,780 (-44%) | 3,197 (-36%) |

Each number is the average of two parts of 30 seconds. After 10 seconds, the service often hasn't recovered from the last snapshot yet, and a crash could lose up to twice as much work.

## What this doesn't show

- **A service that has run for hours.** Our longest test took 4 minutes. We don't know where the loss stops growing.
- **Other services.** This is our demo service, on a machine with 1 CPU and 512 MB, with writes of 64 bytes.
- **Lifeline without snapshots.** "With Resurgo" is both together, so its own share isn't known.

## What we checked beside Quorum

- **Every number was worked out again** from the raw files, by two scripts that share no code with Quorum. They agree with all 36.
- **The service counted too.** It numbers each write itself. Its own count fits in all 36, no number is missing, and nobody else wrote.
- **The clients weren't what was slow.** Between a reply and the next write, they did nothing for less than 0.3% of the time.
- **The new strict mode does what it says.** In its six measurements, no write was confirmed while a snapshot was being taken.
- **The split was worked out in two ways,** and both give the same.
- **The check can fail.** We damaged copies in six ways, such as one missing write among 51,760 or a changed number. It noticed all six.
- **Nothing was left behind** in the cluster.

The raw call logs, `history.jsonl`, are up to 28 MB each. They aren't in git, but on our test server. The files of the later tests aren't in git either.
