"""The power is cut while there is only the first snapshot. Usage: early.py <times>. RESURGO names the binary."""
import lab, sys
from tests import *

def early(n):
    power("on", "worker-0"); power("on", "worker-1"); both_alive(); clean(); s = Service("shop", "worker-0")
    log = lab.OUT / "lifeline.log"; old = len(log.read_text().splitlines()) if log.exists() else 0
    lines = lambda what: [one for one in log.read_text().splitlines()[old:] if what in one]
    boot = wait("an answer", lambda: ask(s.address), 30)["boot"]; life = Lifeline("60s", state=f"state-{lab.OUT.name}-{n}")
    try:
        wait("the first snapshot and its boot id", lambda: (life.state / "boots.json").exists(), 60, 0.01); power("off", "worker-0"); when = time.time()
        have = len(ready_points("shop")); say(f"--- early {n}: POWER CUT with {have} ready point(s), boot {boot}")
        wait("the recovery to end", ended(life, 1), 90); time.sleep(14); r = life.recoveries(); now = wait("an answer", lambda: ask(s.address), 30)
        say("recoveries:", [(x["result"], x.get("restarted"), x["steps"][-1]["step"]) for x in r], "boot now", now["boot"], "ids", json.loads((life.state / "boots.json").read_text()), "snapshots:", len(lines("snapshot ready")))
        check(f"early {n}: the memory is back", now["boot"] == boot)
        check(f"early {n}: nobody is told that it is lost", not any(x.get("restarted") for x in r), lines("ALERT")[:2])
    finally: life.stop(); s.probe.stop()

lab.OUT = LAB / "results" / f"early-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True)
for n in range(1, int(sys.argv[1]) + 1):
    try: early(n)
    except (SystemExit, Exception) as error: check(f"early {n}: the test ran to its end", False, repr(error)[:500])
for w in ("worker-0", "worker-1"): power("on", w)
say(f"{sum(1 for r in RESULTS if r[1])} of {len(RESULTS)} checks passed")
