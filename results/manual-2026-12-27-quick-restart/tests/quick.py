"""A worker that loses power and is back before virtax notices. Then, to compare, one whose network fails for as long."""
import lab, tests
from tests import *

def look(stop, out):
    """Writes down every change in what virtax says about the worker and the machine."""
    last = None
    while not stop.is_set():
        try:
            node = [n for n in vx("node", "list", timeout=5)["members"] if n["name"] == "worker-0"][0]; one = named("shop")[0]
            now = {"node": {k: v for k, v in node.items() if not k.startswith(("memory", "disk", "pool", "put"))}, "machine": one}
        except Exception as error: now = {"error": repr(error)[:150]}
        if now != last: out.write(json.dumps([round(time.time(), 2), now]) + "\n"); out.flush(); last = now
        time.sleep(0.3)

def one(what, n):
    for w in ("worker-0", "worker-1"): power("on", w)
    both_alive(); clean(); s = Service("shop", "worker-0"); life = Lifeline("5s"); protected(s, life=life); time.sleep(3)
    before = wait("an answer", lambda: ask(s.address, 5), 30); good = {p["id"] for p in ready_points("shop")}
    events = open(lab.OUT / f"events-{what}-{n}", "w"); follow = subprocess.Popen(["vx", "cluster", "events", "--json"], stdout=events, stderr=subprocess.STDOUT, env=ENV)
    stop = threading.Event(); threading.Thread(target=look, args=(stop, open(lab.OUT / f"seen-{what}-{n}", "w")), daemon=True).start(); time.sleep(2)
    when = time.time(); say(f"--- {what} {n}. Before: {before}, good points {len(good)}")
    if what == "power": power("off", "worker-0"); time.sleep(1); power("on", "worker-0")
    else: tap("worker-0", "down"); time.sleep(8); tap("worker-0", "up")
    say(f"back on {time.time() - when:.1f} s later"); gone = None
    def up():
        while time.time() - when < 40:
            if subprocess.run(["ping", "-c1", "-W1", "10.77.0.20"], capture_output=True).returncode == 0: return say(f"worker-0 answers a ping {time.time() - when:.1f} s after")
            time.sleep(0.2)
    threading.Thread(target=up, daemon=True).start()
    while time.time() - when < 45:
        left = len(good & {p["id"] for p in points("shop")})
        if gone is None and not left: gone = time.time() - when
        time.sleep(0.5)
    after = wait("an answer", lambda: ask(s.address, 5), 30); last, first = s.probe.outage(when)
    say(f"answers again {first[1] - when:.1f} s after. Now: {after}. All good points gone after: {gone and round(gone, 1)} s. Recoveries: {len(life.recoveries())}")
    check(f"{what} {n}: the memory is still there", after["boot"] == before["boot"], (before["boot"], after["boot"]))
    say("Lifeline said since:", [line for line in life.log.read_text().splitlines() if "snapshot ready" not in line][-12:])
    stop.set(); follow.terminate(); life.stop(); s.probe.stop()

lab.OUT = LAB / "results" / f"quick-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True); shutil.rmtree(LAB / "state", ignore_errors=True)
try:
    for what, n in [(one, n) for n, one in enumerate(sys.argv[1:], 1)]: one(what, n); shutil.rmtree(LAB / "state", ignore_errors=True)
except (SystemExit, Exception) as error: check("the test ran to its end", False, repr(error))
finally: sh("pkill", "-x", "resurgo", check=False); tap("worker-0", "up")
