# Faster recovery, and a strict mode that doesn't wait for snapshots, 30 December 2026

Two things changed today. Lifeline now asks each server and its power switch itself, so it no longer waits for virtax to call a worker dead. And the strict proxy no longer holds replies until a snapshot covers them: it remembers the writes, and tells a new copy what its snapshot doesn't have.

These are Quorum's first runs with that code, on our second test cluster with virtax 0.1.23. All times are in UTC. They are **not** Resurgo's final results: they are from before the code freeze, so the report shows them but doesn't count them.

**All thirteen runs passed, and in the eight strict ones none of 21,031 confirmed writes was lost.**

| Run | Fault | Service back after | A write confirmed after | Confirmed work lost |
|---|---|---|---|---|
| [`r-20261230-151012`](../r-20261230-151012/summary.json) | Power cut, strict | 1.3 s | 2.5 s | none of 2,654 |
| [`r-20261230-151141`](../r-20261230-151141/summary.json) | Power cut | 1.3 s | 1.3 s | 0.6 s |
| [`r-20261230-151255`](../r-20261230-151255/summary.json) | Network cut, strict | 3.8 s | 4.8 s | none of 2,574 |
| [`r-20261230-151424`](../r-20261230-151424/summary.json) | Paused worker program, strict | 17.8 s | 18.6 s | none of 2,917 |
| [`r-20261230-151614`](../r-20261230-151614/summary.json) | Network cut | 3.9 s | 4.1 s | 2.5 s |
| [`r-20261230-151838`](../r-20261230-151838/summary.json) | Power cut, strict | 1.0 s | 1.3 s | none of 2,741 |
| [`r-20261230-152009`](../r-20261230-152009/summary.json) | Power cut, strict | 1.1 s | 1.5 s | none of 2,782 |
| [`r-20261230-152136`](../r-20261230-152136/summary.json) | Power cut | 1.2 s | 1.1 s | 4.7 s |
| [`r-20261230-152250`](../r-20261230-152250/summary.json) | Network cut, strict | 3.6 s | 3.9 s | none of 2,676 |
| [`r-20261230-152417`](../r-20261230-152417/summary.json) | Network cut | 3.8 s | 4.0 s | 2.1 s |
| [`r-20261230-154001`](../r-20261230-154001/summary.json) | Power cut | 1.2 s | 1.2 s | 2.8 s |
| [`r-20261230-154608`](../r-20261230-154608/summary.json) | Paused worker program, strict | 11.6 s | 12.6 s | none of 2,250 |
| [`r-20261230-154724`](../r-20261230-154724/summary.json) | Network cut, strict | 3.6 s | 3.9 s | none of 2,437 |

- **The first five led to a fix.** The proxy tried the new copy for a whole second before it asked again, so a write was confirmed about a second later than it had to be. Since the sixth run it tries for 0.2 s.
- **A paused program takes as long as before.** The server and its machines still answer, so only virtax can tell that something is wrong, and that takes it 8 to 15 seconds. The old copy goes on until Lifeline cuts the power, so the service is only away for a moment at the end.
- **The last two asked on another port.** Lifeline's watch first used the workers' SSH port, five times a second. Their SSH server took that for an attack and refused every login from our host for 16 seconds at a time, 39 times in half an hour. Now the watch asks on port 9, where nothing listens and the kernel itself refuses. Since then, no login was refused.
- **The harder cases** of the same day are [on their own page](../manual-harder-cases/README.md).

## A server that is on again after a moment

A worker can lose its power and be on again before virtax notices. Its machines used to start without their memory then, and Lifeline could only raise an alert. Now it sees the silence itself. We tried it by hand, with [this script](quick-restarts.sh), which switches the power of the worker off and on:

| Power off for | The machine answers again after | Its memory |
|---|---|---|
| 0.5 s | 3.8 s, on the other worker | kept |
| 1.2 s | 1.2 s, on the other worker | kept |

In the first try, the power switch said "on" again when Lifeline asked. So Lifeline waited for its 3 seconds, cut the power once more, and restored the machine. The third try never began, because our script set up its machine before the last one was cleaned away. [The log](quick-restarts.log) has all three.

## Two machines at once

With [the test of 26 December](../manual-2026-12-26-lifeline/tests/tests.py), Lifeline moved two machines after one power cut. Both had their memory, and there was one copy of each once the worker was back. [Its log](two-machines/log) says that they answered again after 4.0 and 4.5 s.

That is longer than above, although Lifeline was done after 2.2 and 2.5 s. This test's service is a Python program that changes 5 MB of its memory every second. Virtax loads the memory of a restored machine when it is used, so such a machine needs a moment before it answers.

12 of the 14 checks passed. The other two looked at virtax's list just after the recovery, and it still named both old copies as running on `worker-0`. That server was off, so they were not. They went away once it was back.

## False alarms

[Three network failures of 2 seconds each, and a restart of the control server](false-alarms/log). Lifeline suspected a worker each time, saw it answer again, and cut nobody's power. The same copy ran all the time.

## A firewall that closes the watched port

In the review of this change, David turned on a firewall that drops port 9. The worker was healthy and its service answered, but Lifeline cut its power 2.8 s later. With the firewall on the spare worker instead, Lifeline took that one for dead and had nowhere to restore to.

Now Lifeline asks once on port 22 before it calls a silent worker dead. We repeated both cases with [this script](firewall/test.sh), and then cut the power of the worker with the machine on it:

| Port 9 is dropped on | Lifeline cuts the healthy worker's power | After the real power cut, the machine answers again in |
|---|---|---|
| [The worker with the machine](firewall/own-worker.log) | no | 16.8 s, because only virtax could tell |
| [The spare worker](firewall/spare-worker.log) | no | 1.5 s |
| [Both workers](firewall/both-workers.log) | no | 2.2 s |

The memory was kept each time. The third row wasn't planned: our script had left the first rule in place.

Once Lifeline goes by virtax for a worker, a power cut there takes as long as it did before Lifeline had its own watch. The log says so at that moment, and names the port to let through.

After that change, three more of Quorum's runs passed, about as fast as the ones above:

| Run | Fault | Service back after | A write confirmed after | Confirmed work lost |
|---|---|---|---|---|
| [`r-20261230-182725`](../r-20261230-182725/summary.json) | Network cut, strict | 3.8 s | 4.5 s | none of 2,612 |
| [`r-20261230-182842`](../r-20261230-182842/summary.json) | Power cut, strict | 1.3 s | 1.7 s | none of 2,358 |
| [`r-20261230-182948`](../r-20261230-182948/summary.json) | Network cut | 3.8 s | 4.3 s | 1.9 s |
