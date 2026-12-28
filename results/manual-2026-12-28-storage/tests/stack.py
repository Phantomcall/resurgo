"""The whole stack: demo service, load clients, Lifeline and the strict proxy, with real power cuts.
usage: stack.py <normal|strict> [power cuts]. Judges promises 1, 2, 4, 5 and the memory as the PRD describes."""
import lab, sys, os, time, json, threading, subprocess, urllib.request, shutil, collections
import tests; from tests import *
R = str(HOME / "resurgo/target/release") + "/"
get = lambda address, path, timeout=1.0: json.loads(urllib.request.urlopen(f"http://{address}{path}", timeout=timeout).read())

class Kv:
    """The demo service in a virtax machine. The machine fetches the program from this host when it is made."""
    def __init__(self, name, on):
        b = base(); self.name = name; boot = vx("disk", "copy", b["disk"], "--name", f"boot-{name}")["id"]; sh("vx", "disk", "wait", boot)
        run = "wget -q http://10.77.0.1:8099/kv-demo -O /usr/local/bin/kv-demo && chmod +x /usr/local/bin/kv-demo && exec /usr/local/bin/kv-demo"
        self.id = vx("machine", "create", boot, "--name", name, "--cpus", "1", "--memory", "512M", "--on", on, "--net", f"eth0={b['net']}", "--known-as",
                     f"eth0={name}", "--wait", "--label", "resurgo/protect=true", "--", "sh", "-c", run, timeout=120)["id"]
        port = vx("port", "allocate", b["range"], "tcp", "--to", f"{self.id}:eth0:8080", "--name", name); self.address = f"10.77.0.100:{port['port']}"
        wait(f"{name} to answer", lambda: get(self.address, "/memory"), 60)

class Ask(threading.Thread):
    """GET /memory every 200 ms, with a limit of 1 s."""
    def __init__(self, address): super().__init__(daemon=True); self.address = address; self.seen = []; self.on = True; self.start()
    def one(self):
        asked = time.time()
        try: self.seen.append((asked, time.time(), get(self.address, "/memory")))
        except Exception: pass
    def run(self):
        while self.on: threading.Thread(target=self.one, daemon=True).start(); time.sleep(0.2)

def main(mode, cuts):
    strict = mode == "strict"; s = Kv("shop", "worker-0"); probe = Ask(s.address); worker = "worker-0"
    proxy = strict_proxy(s.address) if strict else None; time.sleep(0.5); life = Lifeline("5s", strict=strict)
    path = lab.OUT / "history.jsonl"; run = f"r-{mode}-{time.strftime('%H%M%S')}"
    load = subprocess.Popen([R + "resurgo-load", "--target", "127.0.0.1:7701" if strict else s.address, "--run", run, "--clients", "8", "--timeout", "60s" if strict else "10s", "--pause", "1s", "--out", str(path)],
                            stdout=(lab.OUT / "load.log").open("w"), stderr=subprocess.STDOUT)
    faults = []
    try:
        protected(s, life=life); time.sleep(16)
        for n in range(1, cuts + 1):
            both_alive(); protected(s, life=life); time.sleep(random.uniform(0, 5)); before = probe.seen[-1][2]; known = {p["id"]: p for p in points("shop")}; have = len(life.recoveries())
            when = time.time(); power("off", worker); off = time.time(); say(f"POWER CUT {n} on {worker}"); 
            while time.time() < when + 60 and len(life.recoveries()) <= have: known.update({p["id"]: p for p in points("shop")}); time.sleep(0.5)
            wait("the recovery to end", ended(life, have + 1), 90); one = life.recoveries()[-1]; check(f"cut {n}: {one['id']} is done", one["result"] == "done", one.get("reason"))
            first = wait("a good answer", lambda: next((x for x in list(probe.seen) if x[0] > off), None), 60); after = first[2]
            check(f"cut {n}: promise 4, a good answer within 30 s", first[1] - when < 30, f"{first[1] - when:.1f} s")
            check(f"cut {n}: the memory survived", after["started_at"] == before["started_at"] and 0 < after["counter"] <= before["counter"] + 20, f"{before} then {after}")
            faults.append((when, one["point"], known.get(one["point"]))); time.sleep(8); power("on", worker); both_alive(); time.sleep(12)
            now = named("shop"); check(f"cut {n}: one copy after {worker} is back", len(now) == 1 and on(now[0]) != worker, [(m["id"], on(m)) for m in now]); worker = other(worker)
        load.terminate(); code = load.wait(70); time.sleep(1); check("resurgo-load ended without an error", code == 0, (lab.OUT / "load.log").read_text().strip()[-300:])
        calls = [json.loads(line) for line in path.read_text().splitlines()]; ok = [c for c in calls if c["result"] == "ok"]; log = wait("the log", lambda: get(s.address, "/log?from=0", 30), 60)
        (lab.OUT / "log.json").write_text(json.dumps(log)); there = {(e["client"], e["seq"]): e for e in log}
        lost = [c for c in ok if (c["client"], c["seq"]) not in there]; say("calls:", dict(collections.Counter(c["result"] for c in calls)), f"stored {len(log)}, confirmed and lost {len(lost)}")
        for n, (when, point, made) in enumerate(faults, 1):
            again = min((c["end_ns"] / 1e9 for c in ok if c["start_ns"] / 1e9 > when + 1 or c["end_ns"] / 1e9 > when + 2), default=0); say(f"cut {n}: writes are confirmed again {again - when:.1f} s after the cut")
            mine = [c for c in lost if (faults[n - 2][0] if n > 1 else 0) < c["end_ns"] / 1e9 <= when + 2]
            if mine: say(f"cut {n}: {len(mine)} confirmed writes lost, the oldest confirmed {when - min(c['end_ns'] for c in mine) / 1e9:.2f} s before the cut")
            say(f"cut {n}: point {point}: {json.dumps(made)[:400]}")
        holes = []
        for client in {c["client"] for c in ok}:
            for n, (when, _, _) in enumerate(faults):
                old = sorted(c["seq"] for c in ok if c["client"] == client and (faults[n - 1][0] if n else 0) < c["end_ns"] / 1e9 <= when); kept = [q for q in old if (client, q) in there]
                if kept: holes += [(client, q) for q in old if q < max(kept) and (client, q) not in there]
        check("promise 2, no holes", not holes, holes[:5]); check("stored values and numbers match what clients were told", all(there[k]["index"] == c["index"] for c in ok if (k := (c["client"], c["seq"])) in there))
        if strict: check("promise 5, no confirmed write is lost", not lost and len(ok) > 50, f"{len(lost)} of {len(ok)}")
    finally:
        probe.on = False; load.kill(); life.stop()
        if proxy: proxy.kill()

if __name__ == "__main__":
    lab.OUT = LAB / "results" / f"stack-{sys.argv[1]}-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True); shutil.rmtree(LAB / "state", ignore_errors=True)
    server = subprocess.Popen([sys.executable, "-m", "http.server", "8099", "--bind", "10.77.0.1", "--directory", str(HOME / "static")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try: both_alive(); clean(); main(sys.argv[1], int(sys.argv[2]) if len(sys.argv) > 2 else 2)
    except (SystemExit, Exception) as error: check("the test ran to its end", False, repr(error)[:600])
    finally:
        server.kill(); sh("pkill", "-x", "resurgo", check=False)
        if (LAB / "state/recoveries").exists(): shutil.copytree(LAB / "state/recoveries", lab.OUT / "recoveries")
    bad = [one for one in RESULTS if not one[1]]; say(f"{len(RESULTS) - len(bad)} of {len(RESULTS)} checks passed")
