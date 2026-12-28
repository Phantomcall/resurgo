# The cluster that `build.sh` built, 28 December 2026

One command built the test cluster from nothing on `quorum-lab`, a boxd machine with 8 CPUs and 32 GB, with virtax 0.1.23. The packages were already on the host from an earlier build. These are **not** Resurgo's final results: Quorum did not run them. Lifeline did not either: `3-gate1.sh` restores by itself. All times are in UTC.

**The build** took 5 minutes 47 seconds, with the first power cut in it. `build.txt` has what it printed.

**Two power cuts, both passed all three checks.**

| Test | virtax said worker-0 was dead after | Answered again after | Memory | Copies at the end |
|---|---|---|---|---|
| `021236`, part of the build | 12.3 s | 14.8 s | Kept | One, on worker-1 |
| `021724`, with `run.sh` | 10.1 s | 13.4 s | Kept | One, on worker-1 |

**`power` says `off` only when the server's process is gone** (`power.txt`). Its answers were compared with the host's list of processes.

| worker-0 | `power status` | Its process |
|---|---|---|
| Running | `on` | There |
| After `power off`, which took 0.1 s | `off` | Gone, and no answer to a ping |
| The cluster's folder is missing | `unknown`, and `power off` fails | Not looked for |

**Ubuntu doesn't update itself** (`updates.txt`). 42 packages on worker-1 could be updated. Both of Ubuntu's update jobs, started by hand, ended in 0.2 seconds and changed no package and no package list.

Each test leaves its old disk, its snapshots, a port and a network behind. `run.sh` removes only the machines.
