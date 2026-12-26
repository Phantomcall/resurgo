"""How the internal names behave around a power cut: two recovered machines, and one that nothing touches."""
import lab, tests
from tests import *

LOOK = """
import socket,time,json,sys,urllib.request as u
end=time.time()+float(sys.argv[1])
while time.time()<end:
    for name in sys.argv[2:]:
        t=time.time();ip=None
        try:
            ip=socket.getaddrinfo(name,8080,socket.AF_INET)[0][4][0]; took=time.time()-t; out=json.loads(u.urlopen(f'http://{ip}:8080/',timeout=2).read())['boot']
        except Exception as e: took=time.time()-t; out='ERR '+type(e).__name__+' '+str(e)
        print(json.dumps([t,name,ip,round(took,2),out]),flush=True)
    time.sleep(.2)
"""

def names(cycles=6):
    eyes(); services = [Service(f"shop-{n}", "worker-0", churn=5) for n in range(2)]
    still = {w: Service(f"shop-still-{w[-1]}", w, protect=False) for w in ("worker-0", "worker-1")}
    life = Lifeline("5s"); worker = "worker-0"
    for cycle in range(cycles):
        both_alive(); eyes(); target = other(worker)
        for w, s in still.items():
            if "running" not in json.dumps(named(s.name)[0]["phase"]).lower(): sh("vx", "machine", "start", s.id, "--wait", timeout=90)
        protected(*services, life=life); have = len(life.recoveries()); boots = {s.name: wait("an answer", lambda: ask(s.address, 5), 30)["boot"] for s in services}
        eye = named(f"eye-{target[-1]}")[0]["id"]; wait("the helper to run programs", lambda: sh("vx", "machine", "exec", eye, "--no-terminal", "--", "python3", "-c", "print(1)", timeout=20), 60); out = open(lab.OUT / f"names-{cycle}", "w")
        look = subprocess.Popen(["vx", "machine", "exec", eye, "--no-terminal", "--", "python3", "-c", LOOK, "50", "shop-0", "shop-1", still[target].name], stdout=out, stderr=subprocess.STDOUT, env=ENV)
        time.sleep(4); when = time.time(); power("off", worker); say(f"POWER CUT on {worker}")
        wait("the recoveries to end", ended(life, have + 2), 90); ended_at = time.time(); look.wait(90); out.close()
        rows = [json.loads(line) for line in open(lab.OUT / f"names-{cycle}") if line.startswith("[")]
        for name in ("shop-0", "shop-1", still[target].name):
            mine = [r for r in rows if r[1] == name]; bad = [r for r in mine if r[4].startswith("ERR")]
            good = [r for r in mine if name in boots and r[4] == boots[name] and r[0] > ended_at] or [r for r in mine if name not in boots and not r[4].startswith("ERR") and r[0] > ended_at]
            say(f"{name}: {len(mine)} lookups, failed at", " ".join(f"{r[0]-when:+.1f}s({'dns' if r[2] is None else 'connect'},{r[3]}s)" for r in bad) or "never", f"| recoveries seen ended {ended_at-when:+.1f}s, answers again by name {good[0][0]-when:+.1f}s" if good else "| NEVER ANSWERS AFTER")
            check(f"{name}: its name works in the end", bool(good) and not mine[-1][4].startswith("ERR"), mine[-1:])
        power("on", worker); both_alive(); worker = target
    life.stop()

tests.names = names
if __name__ == "__main__":
    lab.OUT = LAB / "results" / f"pr5-names-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True); shutil.rmtree(LAB / "state", ignore_errors=True)
    try:
        for one in ("worker-0", "worker-1"): power("on", one); tap(one, "up")
        both_alive(); clean(); names(int(sys.argv[1]))
    except (SystemExit, Exception) as error: check("the test ran to its end", False, repr(error))
    finally: sh("pkill", "-x", "resurgo", check=False)
    say(f"names: {sum(1 for r in RESULTS if r[1])} of {len(RESULTS)} checks passed")
