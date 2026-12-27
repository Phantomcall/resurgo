"""A worker that restarts without virtax noticing, with dead_after = 60. Usage: restart.py <power|network|strict>..."""
import lab, sys, importlib; sys.modules["tests"] = importlib.import_module("tests-patient"); import tests
from tests import *

def begin(strict=False):
    life = Lifeline("5s", strict=strict); life.stop(); shutil.rmtree(LAB / "state", ignore_errors=True)
    life.config.write_text('dead_after = "60s"\n' + life.config.read_text()); life.start(); return life

def cli(life, *words, timeout=200):
    ran = subprocess.run([lab.BIN, "--config", str(life.config), *words], capture_output=True, text=True, env=ENV, cwd=LAB, timeout=timeout)
    return ran.returncode, (ran.stdout + ran.stderr).strip()

def quick(): power("off", "worker-0"); time.sleep(1); power("on", "worker-0")
def ask_long(s): return wait("an answer", lambda: ask(s.address, 5), 90)

def one(what, n):
    for w in ("worker-0", "worker-1"): power("on", w)
    both_alive(); clean(); s = Service("shop", "worker-0"); proxy = writers = None
    if what == "strict": proxy = subprocess.Popen([sys.executable, str(LAB / "sproxy.py"), s.address]); time.sleep(0.5)
    life = begin(what == "strict"); protected(s, life=life)
    if what == "strict": writers = Writers("127.0.0.1:7701", 8, "strict", patience=30); wait("confirmed writes", lambda: len(writers.confirmed) > 30, 60)
    time.sleep(3); before = ask_long(s); good = {p["id"] for p in ready_points("shop")}; when = time.time(); say(f"--- {what} {n}. Before: {before}")
    try:
        if what == "network":
            tap("worker-0", "down"); time.sleep(8); tap("worker-0", "up"); time.sleep(60)
            check(f"{what} {n}: no false alarm", not life.recoveries() and ask_long(s)["boot"] == before["boot"], life.lines("ALERT"))
            check(f"{what} {n}: snapshots go on", not good & {p["id"] for p in ready_points("shop")}); return
        quick(); wait("the alert", lambda: life.recoveries(), 120); noticed = time.time(); r = life.recoveries()[0]
        check(f"{what} {n}: the restart is noticed", r.get("restarted") and r["result"] == "failed", f"{noticed - when:.1f} s after the power cut, {r['reason']}")
        check(f"{what} {n}: the memory was really gone", ask_long(s)["boot"] != before["boot"])
        time.sleep(20); left = {p["id"] for p in ready_points("shop")}
        check(f"{what} {n}: only good points are left", len(left) == 3 and r["point"] in left and len(left & good) >= 2, (sorted(good), sorted(left), r["point"]))
        say(cli(life, "status")[1])
        sent = len(writers.confirmed) if writers else 0
        if writers: check(f"{what} {n}: no reply went out since the restart", not writers.between(when + 5, time.time()), sent)
        asked = time.time(); code, text = cli(life, "restore", "shop"); say(text[-600:]); after = ask_long(s)
        check(f"{what} {n}: the memory is back", code == 0 and after["boot"] == before["boot"] and after["counter"] > before["counter"] - 100, f"{time.time() - asked:.1f} s, {before} and {after}")
        wait("new snapshots", lambda: len({p["id"] for p in ready_points("shop")} - left) >= 2, 60)
        check(f"{what} {n}: it is protected again, one copy, no new alarm", len(life.recoveries()) == 2 and len(named("shop")) == 1, [x["result"] for x in life.recoveries()])
        if writers:
            wait("a new confirmed write", lambda: len(writers.confirmed) > sent, 90); writers.on = False; time.sleep(1)
            have = set(json.loads(urllib.request.urlopen(f"http://{s.address}/log", timeout=10).read())); lost = [w for w in writers.confirmed if f"strict{w[0]}:{w[1]}" not in have]
            check(f"{what} {n}: no confirmed write is lost", not lost, f"{len(lost)} of {len(writers.confirmed)}")
    finally:
        if writers: writers.on = False
        if proxy: proxy.kill()
        life.stop(); s.probe.stop()

lab.OUT = LAB / "results" / f"restart-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True)
for n, what in enumerate(sys.argv[1:], 1):
    try: one(what, n)
    except (SystemExit, Exception) as error: check(f"{what} {n}: the test ran to its end", False, repr(error)[:600])
sh("pkill", "-x", "resurgo", check=False); tap("worker-0", "up"); say(f"{sum(1 for r in RESULTS if r[1])} of {len(RESULTS)} checks passed")
