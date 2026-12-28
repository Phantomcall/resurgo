"""How fast snapshots fill virtax's shared pool, and what happens when it is full.
usage: pool.py rate <normal|strict> <seconds> [idle seconds]
       pool.py fill <seconds to watch once it is full>"""
import lab, sys, os, time, json, threading, subprocess, shutil, collections
import stack; from stack import *
MIB = 1 << 20; RAW = HOME / "cluster/pool.raw"; CAP = 1500

def pool():
    got = vx("cluster", "pool", timeout=15); v = got["volumes"][0]; g = lambda k: int(v.get(k) or 0)
    return {"size": g("size"), "used": g("used"), "handed": g("handed"), "reserve": int(got.get("reserve") or 0), "host": os.stat(RAW).st_blocks * 512}

class Meter(threading.Thread):
    """Every 2 s: the pool, and how many snapshots of `name` were ever ready."""
    def __init__(self, name):
        super().__init__(daemon=True); self.name, self.seen, self.rows, self.on = name, set(), [], True; self.file = (lab.OUT / "pool.jsonl").open("a"); self.start()
    def run(self):
        threading.Thread(target=self.count, daemon=True).start()
        while self.on:
            try: row = dict(at=time.time(), snapshots=len(self.seen), **pool()); self.rows.append(row); self.file.write(json.dumps(row) + "\n"); self.file.flush()
            except Exception as e: say("no answer about the pool:", repr(e)[:200])
            time.sleep(2)
    def count(self):
        while self.on:
            try: self.seen |= {p["id"] for p in ready_points(self.name)}
            except Exception: pass
            time.sleep(0.4)

def between(a, b, what):
    n, s = b["snapshots"] - a["snapshots"], b["at"] - a["at"]; used = b["used"] - a["used"]; per = used / s; left = b["size"] - b["reserve"]
    say(f"{what}: {n} snapshots in {s:.0f} s ({n / s * 60:.1f} a minute), pool +{used / MIB:.0f} MiB = {used / MIB / max(1, n):.1f} MiB each, real disk +{(b['host'] - a['host']) / MIB:.0f} MiB"
        + (f"; {left / (1 << 30):.0f} GiB may be used, which lasts {left / per / 3600:.2f} h" if per > 0 else "; it doesn't grow"))

def start(mode, pause="1s"):
    strict = mode == "strict"; s = Kv("shop", "worker-0"); proxy = strict_proxy(s.address) if strict else None; time.sleep(0.5); life = Lifeline("5s", strict=strict)
    load = subprocess.Popen([R + "resurgo-load", "--target", "127.0.0.1:7701" if strict else s.address, "--run", f"r-{mode}-{time.strftime('%H%M%S')}", "--clients", "8", "--pause", pause,
        "--timeout", "60s" if strict else "10s", "--out", str(lab.OUT / "history.jsonl")], stdout=(lab.OUT / "load.log").open("w"), stderr=subprocess.STDOUT)
    return s, proxy, life, load

def rate(mode, seconds, idle):
    s, proxy, life, load = start(mode); meter = Meter("shop")
    try:
        protected(s, life=life); time.sleep(8); a = meter.rows[-1]; time.sleep(seconds); b = meter.rows[-1]; between(a, b, f"{mode}, 8 clients with a pause of up to 1 s")
        load.terminate(); load.wait(70); say((lab.OUT / "load.log").read_text().strip().splitlines()[-1])
        if idle: time.sleep(8); a = meter.rows[-1]; time.sleep(idle); between(a, meter.rows[-1], f"{mode}, nobody writes")
    finally:
        meter.on = False; load.kill(); life.stop(); proxy and proxy.kill()

FILL = "import os,time\nfs=[open(f'/d{n}/x','r+b' if os.path.exists(f'/d{n}/x') else 'w+b') for n in range(8)]\nwhile 1:\n  for f in fs: f.seek(0); f.write(os.urandom(4096)); f.flush(); os.fsync(f.fileno())\n  time.sleep(.1)"
class Filler(threading.Thread):
    """A machine that writes 4 KB to each of 8 disks all the time, with a snapshot of it after another. It fills the pool fast."""
    def __init__(self, n):
        super().__init__(daemon=True); self.name = f"fill-{n}"; b = base(); boot = vx("disk", "copy", b["disk"], "--name", f"boot-{self.name}")["id"]; self.disks = [boot]; words = []
        for k in range(8): d = vx("disk", "create", "1G", "--name", f"data-{self.name}-{k}")["id"]; self.disks.append(d); words += ["--block", f"d{k}={d}:/d{k}"]
        for d in self.disks: sh("vx", "disk", "wait", d)
        self.id = vx("machine", "create", boot, "--name", self.name, "--cpus", "1", "--memory", "256M", "--on", "worker-0", "--net", f"eth0={b['net']}", *words, "--wait", "--", "python3", "-c", FILL, timeout=120)["id"]
        self.on, self.made, self.last = True, 0, ""; self.start()
    def run(self):
        old = []
        while self.on:
            try:
                p = vx("machine", "capture", self.id, "--name", f"{self.name}-{self.made}", timeout=30)["id"]; old.append(p); sh("vx", "point", "wait", p, timeout=30); self.made += 1
                while len(old) > 1: sh("vx", "point", "remove", old.pop(0), check=False, timeout=30)
            except Exception as e:
                if self.last != repr(e)[:60]: say(f"{self.name}: snapshot {self.made} failed:", repr(e)[:300])
                self.last = repr(e)[:60]; time.sleep(1)

def last_ok():
    calls = [json.loads(l) for l in (lab.OUT / "history.jsonl").read_text().splitlines()[-400:] if l.endswith("}")]; return max((c["end_ns"] / 1e9 for c in calls if c["result"] == "ok"), default=0)

def look(what, life):
    say(f"--- {what}"); 
    for words in (["machine", "list"], ["cluster", "pool"]):
        try: print(sh("vx", *words, check=False, timeout=15), flush=True)
        except Exception as e: say(repr(e)[:200])
    try: say("resurgo status:", *life.command("status", timeout=20))
    except Exception as e: say("resurgo status:", repr(e)[:200])

def fill(after):
    s, proxy, life, load = start("normal"); meter = Meter("shop"); protected(s, life=life); fillers = [Filler(n) for n in range(4)]; probe = Ask(s.address); began = time.time(); told = 0; full = None
    try:
        while time.time() < began + CAP:
            time.sleep(1); r = meter.rows[-1]; left = r["size"] - r["reserve"] - r["used"]
            if time.time() - told > 20: told = time.time(); say(f"used {r['used'] >> 30} GiB, handed {r['handed'] >> 30}, reserve {r['reserve'] >> 30}, size {r['size'] >> 30}, real disk {r['host'] / 2**30:.1f}; snapshots of the fillers {sum(f.made for f in fillers)}, of shop {r['snapshots']}; last confirmed write {time.time() - last_ok():.1f} s ago")
            if time.time() - last_ok() > 12: full = time.time(); break
        if not full: say("NOT FULL in time"); return
        r = meter.rows[-1]; say(f"SHOP CONFIRMS NO WRITES since {time.strftime('%T', time.localtime(last_ok()))}, {time.time() - last_ok():.0f} s. used {r['used'] >> 30} of {r['size'] >> 30} GiB, reserve {r['reserve'] >> 30}, handed {r['handed'] >> 30}")
        look("right after", life); time.sleep(after); look(f"{after} s later", life)
        seen = [x for x in list(probe.seen) if x[0] > full]; say(f"reads of the memory since then: {len(seen)} answered of about {int((time.time() - full) * 5)}; snapshots of shop ready since then: {len(meter.seen) - r['snapshots']}")
        say("Lifeline's last words:"); print("\n".join(life.log.read_text().splitlines()[-25:]), flush=True)
        if "restore" in sys.argv:
            t = time.time(); say("resurgo restore shop:", *life.command("restore", "shop", timeout=120)); 
            try: wait("a confirmed write after the restore", lambda: last_ok() > t, 60); say(f"writes are confirmed again {last_ok() - t:.1f} s after asking for the restore")
            except SystemExit as e: say(str(e))
            look("after the restore", life)
        t = time.time(); say("removing the fillers and their disks")
        for f in fillers: f.on = False
        for f in fillers:
            for words in (["machine", "stop", f.id, "--force"], ["machine", "remove", f.id]):
                q = time.time()
                try: sh("vx", *words, timeout=40); say(f"{f.name}: {' '.join(words[:2])} took {time.time() - q:.1f} s")
                except Exception as e: say(f"{f.name}: {' '.join(words[:2])} after {time.time() - q:.1f} s:", repr(e)[:200])
        for p in vx("point", "list")["points"]:
            if (p.get("name") or "").startswith("fill-"): sh("vx", "point", "remove", p["id"], check=False)
        for f in fillers:
            for d in f.disks: sh("vx", "disk", "remove", d, check=False)
        try: wait("a confirmed write", lambda: last_ok() > t, 90); say(f"shop confirms writes again {last_ok() - t:.1f} s after the removal began")
        except SystemExit as e: say(str(e))
        time.sleep(15); look("after the removal", life); r = meter.rows[-1]; say(f"used {r['used'] >> 30} GiB, handed {r['handed'] >> 30}, real disk {r['host'] / 2**30:.1f}")
    finally:
        for f in fillers: f.on = False
        meter.on = probe.on = False; load.kill(); life.stop()

def sweep():
    for f in machines():
        if f["name"].startswith("fill-"): sh("vx", "machine", "stop", f["id"], "--force", check=False, timeout=40); sh("vx", "machine", "remove", f["id"], check=False)
    for p in vx("point", "list")["points"]:
        if (p.get("name") or "").startswith("fill-"): sh("vx", "point", "remove", p["id"], check=False)
    for d in vx("disk", "list", "--unused")["disks"]:
        if (d.get("name") or "").startswith(("boot-fill", "data-fill")): sh("vx", "disk", "remove", d["id"], check=False)

if __name__ == "__main__":
    what = sys.argv[1]; lab.OUT = LAB / "results" / f"pool-{'-'.join(sys.argv[1:3])}-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True); shutil.rmtree(LAB / "state", ignore_errors=True)
    server = subprocess.Popen([sys.executable, "-m", "http.server", "8099", "--bind", "10.77.0.1", "--directory", str(HOME / "static")], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        both_alive(); clean(); sweep(); say("empty cluster:", pool())
        rate(sys.argv[2], int(sys.argv[3]), int(sys.argv[4]) if len(sys.argv) > 4 else 0) if what == "rate" else fill(int(sys.argv[2]))
    except (SystemExit, Exception) as error:
        import traceback; say("STOPPED:", repr(error)[:600]); traceback.print_exc()
    finally: server.kill(); sh("pkill", "-x", "resurgo", check=False)
