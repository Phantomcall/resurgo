# Manual power-cut tests, 26 December 2026

These show that the core idea works. They are **not** Resurgo's final results: a person started each run with `scripts/3-gate1.sh`, there was no write load, and no checker.

Setup: virtax 0.1.21, three virtual servers on one boxd machine (8 CPUs, 32 GB), one protected machine with 1 CPU and 512 MB. The machine counts in memory only, ten times a second, so a restart would reset the counter and change its boot id.

| Run | `dead_after` | Reported dead after | First good answer after | Memory kept | Counts |
|---|---|---|---|---|---|
| `043920` | 5 s | | | | No. The public port was not set up, so no power was cut. |
| `044057` | 5 s | 0.2 s | 2.8 s | Yes | No. Healthy workers were already being marked dead, so the timing is false. |
| `044511` | 15 s | 12.9 s | 15.9 s | Yes | Yes |
| `044641` | 15 s | 8.8 s | 11.2 s | Yes | Yes |
| `044758` | 15 s | 6.8 s | 10.0 s | Yes | Yes |

The power was cut about 2 seconds after the last snapshot in each run, so about 2 seconds of counting was lost.

`log` holds the steps. `probe` holds every answer seen by the client, one line each: time, then the reply or `none`.
