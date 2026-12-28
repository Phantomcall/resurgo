"""What virtax says of a machine while a person stops it, and while its worker dies and comes back. No Lifeline runs."""
import lab, tests
from tests import *
for w in ("worker-0", "worker-1"): power("on", w)
both_alive(); clean(); s = Service("shop", "worker-0"); s.probe.stop(); wait("answer", lambda: ask(s.address), 60)
on = True; label = "start"
def key(m): return {k: v for k, v in m.items() if k not in ("shape", "labels", "tags", "inside", "id", "name", "made", "needs")}
def look():
    last = None; begun = time.time()
    while on:
        try: now = (json.dumps(key(named("shop")[0]), sort_keys=True), workers()["worker-0"])
        except Exception as e: now = ("no answer", str(e)[:60])
        if now != last: say(f"   [{label}] +{time.time() - begun:.2f}", *now); last = now
        time.sleep(0.03)
threading.Thread(target=look, daemon=True).start(); time.sleep(1)
def back(): wait("running", lambda: running("shop") and ask(s.address), 90)
label = "forced stop and start"; say("---", label); sh("vx", "machine", "stop", s.id, "--force"); wait("start", lambda: sh("vx", "machine", "start", s.id) or True, 30, 0.01); time.sleep(2); back(); time.sleep(2)
label = "gentle stop and start"; say("---", label); sh("vx", "machine", "stop", s.id, "--grace", "2s"); wait("start", lambda: sh("vx", "machine", "start", s.id) or True, 30, 0.01); time.sleep(2); back(); time.sleep(2)
label = "worker restarts, unnoticed or not"; say("---", label); power("off", "worker-0"); time.sleep(1); power("on", "worker-0"); time.sleep(25); both_alive(); back(); time.sleep(3)
label = "worker dies, noticed, comes back"; say("---", label); power("off", "worker-0"); wait("dead", lambda: workers()["worker-0"] != "alive", 60); power("on", "worker-0"); both_alive(); back(); time.sleep(3); on = False
