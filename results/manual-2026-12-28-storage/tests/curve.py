"""curve.py <pool.jsonl> [from second]: how much of the pool each snapshot keeps, by 30 s and over the whole run"""
import json, sys
rows = [json.loads(l) for l in open(sys.argv[1])]; t0 = rows[0]["at"]; start = float(sys.argv[2]) if len(sys.argv) > 2 else 0; G = 1 << 30; M = 1 << 20
def slope(a, b, what):
    n, s, u = b["snapshots"] - a["snapshots"], b["at"] - a["at"], (b["used"] - a["used"]) / M
    print(f"{what:>14}: {n:4} snapshots, {n / s * 60:6.1f} a minute, used {b['used'] / G:6.1f} GiB, {u / max(1, n):6.1f} MiB each, real disk {b['host'] / G:5.1f} GiB ({(b['host'] - a['host']) / M / max(1, n):5.1f} MiB each), handed {b['handed'] / G:.0f}")
last = rows[0]
for r in rows:
    if r["at"] - last["at"] >= 30: slope(last, r, f"{last['at'] - t0:.0f}-{r['at'] - t0:.0f} s"); last = r
a = next(r for r in rows if r["at"] - t0 >= start); b = rows[-1]; slope(a, b, "all")
