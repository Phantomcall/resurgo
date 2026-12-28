# The first cluster on `quorum-lab`, 27 December 2026

The three scripts on a second host: a new boxd machine with 8 CPUs and 32 GB. They built the cluster, and one machine came back from one power cut. These are **not** Resurgo's final results: Quorum did not run them. Lifeline did not either: `3-gate1.sh` restores by itself. All times are in UTC.

| | |
|---|---|
| virtax on the servers | **0.1.21**, because the scripts still asked for that version. The tools `virtax-install` and `vx` were 0.1.23. |
| virtax said worker-0 was dead after | 9.2 s |
| The machine answered again after | 12.4 s |
| Its memory | Kept: `boot` is `487144bb` before and after. The counter went from 68 back to 56. |
| Copies at the end | One, on worker-1 |

- `logs/` has what each of the three scripts printed.
- `085453/` has the test's own files. `probe` has every answer.

This cluster is replaced by one with virtax 0.1.23, so don't compare its times with later ones.
