"""The two rare cases from Patrick's review of #16. Usage: rare.py <second|quick>...
second: worker-0 dies, and worker-1 restarts just as it has got the machine.
quick: a person stops the machine and starts it again as fast as possible."""
import lab, sys, tests
from tests import *

def second(n):
    power("on", "worker-0"); power("on", "worker-1"); both_alive(); clean(); s = Service("shop", "worker-0"); life = Lifeline("5s"); protected(s, life=life); time.sleep(3)
    boot = wait("an answer", lambda: ask(s.address), 30)["boot"]; good = {p["id"] for p in ready_points("shop")}
    try:
        have = len(life.recoveries()); power("off", "worker-0"); say(f"--- second {n}. POWER CUT on worker-0, boot {boot}")
        def step(): r = life.recoveries(); return len(r) > have and any(x["step"] == "rerouting" for x in r[-1]["steps"])
        wait("the rerouting step", step, 90, 0.02); power("off", "worker-1"); r = life.recoveries()[-1]; say("worker-1 loses power too, at the step", r["steps"][-1]["step"]); time.sleep(1); power("on", "worker-1")
        wait("worker-1 alive and an answer", lambda: ask(s.address), 120); time.sleep(45)
        r = life.recoveries(); now = wait("an answer", lambda: ask(s.address), 30); left = {p["id"] for p in ready_points("shop")}
        say("recoveries:", [(x["result"], x.get("restarted"), x["step"] if "step" in x else x["steps"][-1]["step"]) for x in r[have:]], "boot now", now["boot"], "points of before left:", len(good & left), "of", len(good), "in all", len(left))
        noticed = r[-1].get("restarted"); say("noticed:", noticed)
        check(f"second {n}: the memory is there, or somebody is told and good points are left", now["boot"] == boot or (noticed and good & left))
        code, said = life.command("status"); say(said)
        if noticed:
            power("on", "worker-0"); both_alive(); code, said = life.command("restore", "shop", timeout=120); after = wait("an answer", lambda: ask(s.address), 60)
            check(f"second {n}: resurgo restore brings the memory back", code == 0 and after["boot"] == boot, said[-200:])
    finally: life.stop(); s.probe.stop()

def quick(n):
    power("on", "worker-0"); power("on", "worker-1"); both_alive(); clean(); s = Service("shop", "worker-0"); life = Lifeline("5s"); protected(s, life=life)
    try:
        for how in (["--force"], ["--force"], []):
            have = len(life.recoveries()); boot = wait("an answer", lambda: ask(s.address), 30)["boot"]; begun = time.time()
            sh("vx", "machine", "stop", s.id, *how, timeout=60); a = time.time()
            wait("it to start", lambda: sh("vx", "machine", "start", s.id, timeout=60) or True, 30, 0.01); b = time.time()
            wait("it to run", lambda: running("shop"), 60, 0.02); c = time.time(); wait("an answer", lambda: ask(s.address), 60); time.sleep(12)
            say(f"--- quick {n} {how}: stop took {a - begun:.2f} s, start answered {b - a:.2f} s later, running after {c - a:.2f} s; false alert: {len(life.recoveries()) > have}")
            if len(life.recoveries()) > have: say(life.recoveries()[-1]["reason"]); return
    finally: life.stop(); s.probe.stop()

lab.OUT = LAB / "results" / f"rare-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True)
for n, what in enumerate(sys.argv[1:], 1):
    try: globals()[what](n)
    except (SystemExit, Exception) as error: check(f"{what} {n}: the test ran to its end", False, repr(error)[:500])
for w in ("worker-0", "worker-1"): power("on", w)
say(f"{sum(1 for r in RESULTS if r[1])} of {len(RESULTS)} checks passed")
