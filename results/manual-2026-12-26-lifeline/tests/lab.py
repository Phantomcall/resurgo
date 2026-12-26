"""Tests Lifeline on the test cluster made by scripts/. Runs on the cluster's host. Usage: lab.py <test> [options]"""
import json, os, pathlib, random, re, signal, subprocess, sys, threading, time, urllib.request

HOME = pathlib.Path.home(); LAB = HOME / "lab"; POWER = str(HOME / "scripts/power")
BIN = os.environ.get("RESURGO", str(HOME / "resurgo/target/release/resurgo"))
ENV = dict(os.environ, VIRTAX_API="10.77.0.10", PATH=f"{HOME}/.local/bin:{os.environ['PATH']}",
           VIRTAX_API_KEY=(HOME / "cluster/virtax/.virtax-state/api-key").read_text().strip())
OUT = None

def say(*words):
    line = f"[{time.strftime('%T')}.{int(time.time() * 1000) % 1000:03}] " + " ".join(map(str, words))
    print(line, flush=True)
    if OUT: (OUT / "log").open("a").write(line + "\n")

def sh(*words, check=True, timeout=60):
    ran = subprocess.run(words, capture_output=True, text=True, env=ENV, timeout=timeout)
    if check and ran.returncode: raise RuntimeError(f"{' '.join(words)[:200]}: {(ran.stderr or ran.stdout).strip()}")
    return ran.stdout.strip()

def vx(*words, **how):
    out = sh("vx", *words[:2], "--json", *words[2:], **how)
    return json.loads(out) if out else None

def workers(): return {one["name"]: one["health"] for one in vx("node", "list")["members"] if one["kind"] == "worker"}
def machines(): return vx("machine", "list")["machines"]
def points(name): return [p for p in vx("point", "list", "--label", f"resurgo/machine={name}")["points"]]
def power(what, server): return sh(POWER, what, server)
def other(worker): return "worker-1" if worker == "worker-0" else "worker-0"

def wait(what, check, limit=120, every=0.25):
    end = time.time() + limit
    while time.time() < end:
        try:
            got = check()
            if got: return got
        except Exception as error: got = error
        time.sleep(every)
    raise SystemExit(f"FAILED: waited {limit} s for {what}, last: {got}")

def both_alive(limit=180): wait("both workers alive", lambda: set(workers().values()) == {"alive"}, limit, 0.5)

def check(what, good, detail=""):
    say(("ok    " if good else "FAIL  ") + what, detail); RESULTS.append((what, bool(good), str(detail)))
    return good
RESULTS = []

def base():
    """The image and the network, made once."""
    path = LAB / "base.json"
    if path.exists(): return json.loads(path.read_text())
    disk = vx("disk", "from-image", "docker.io/library/python:3.13-alpine", "--name", "lab-base", timeout=120)["id"]
    sh("vx", "disk", "wait", disk, timeout=180)
    net = vx("network", "create", "--name", "lab")["id"]
    ports = next(one["name"] for one in vx("range", "list")["ranges"] if one["use"] == "ports")
    path.write_text(json.dumps({"disk": disk, "net": net, "range": ports})); return json.loads(path.read_text())

class Service:
    def __init__(self, name, on, protect=True, churn=0):
        b = base(); self.name = name
        boot = vx("disk", "copy", b["disk"], "--name", f"boot-{name}")["id"]
        data = vx("disk", "create", "1G", "--name", f"data-{name}")["id"]
        for disk in (boot, data): sh("vx", "disk", "wait", disk)
        words = ["machine", "create", boot, "--name", name, "--cpus", "1", "--memory", "512M", "--on", on, "--net",
                 f"eth0={b['net']}", "--known-as", f"eth0={name}", "--block", f"data={data}:/data", "--env", f"CHURN={churn}", "--wait"]
        if protect: words += ["--label", "resurgo/protect=true", "--tag", "lab"]
        self.id = vx(*words, "--", "python3", "-c", (LAB / "app.py").read_text(), timeout=120)["id"]
        port = vx("port", "allocate", b["range"], "tcp", "--to", f"{self.id}:eth0:8080", "--name", name)
        self.port_id = port["id"]; self.address = f"10.77.0.100:{port['port']}"
        wait(f"{name} to answer", lambda: ask(self.address), 60)
        self.probe = Probe(self)

def ask(address, timeout=1.0):
    return json.loads(urllib.request.urlopen(f"http://{address}/", timeout=timeout).read())

class Probe:
    """Asks the service every 0.1 s and keeps every answer: when asked, when answered, what."""
    def __init__(self, service):
        self.seen = []; self.on = True; self.service = service; self.lock = threading.Lock()
        self.file = (OUT / f"probe-{service.name}").open("a") if OUT else None
        threading.Thread(target=self.run, daemon=True).start()
    def run(self):
        while self.on: threading.Thread(target=self.one, daemon=True).start(); time.sleep(0.1)
    def one(self):
        asked = time.time()
        try: got = ask(self.service.address)
        except Exception: got = None
        with self.lock:
            self.seen.append((asked, time.time(), got))
            if self.file: self.file.write(f"{asked:.3f} {time.time():.3f} {json.dumps(got)}\n"); self.file.flush()
    def stop(self): self.on = False
    def good(self): return [one for one in self.seen if one[2]]
    def outage(self, cut):
        """The last good answer before the longest silence after the cut, and the first good one after it."""
        good = sorted((one for one in self.good() if one[1] > cut - 3), key=lambda one: one[1])
        return max(zip(good, good[1:]), key=lambda two: two[1][1] - two[0][1])

class Lifeline:
    def __init__(self, every="5s", state="state", off=None, status=None, env=None, strict=False):
        self.state = LAB / state; self.log = (OUT or LAB) / "lifeline.log"; self.config = LAB / f"{state}.toml"
        lines = [f'snapshot_every = "{every}"', "keep_ready = 3", 'confirm_after = "2s"', f"strict = {str(strict).lower()}",
                 f'state_dir = "{self.state}"', 'status_listen = "127.0.0.1:7600"']
        for worker in ("worker-0", "worker-1"):
            lines += [f"[power.{worker}]", f'off = "{(off or POWER + " off {}").format(worker)}"', f'on = "{POWER} on {worker}"',
                      f'status = "{(status or POWER + " status {}").format(worker)}"']
        self.config.write_text("\n".join(lines) + "\n"); self.env = dict(ENV, **(env or {})); self.start()
    def start(self):
        self.process = subprocess.Popen([BIN, "--config", str(self.config), "run"], stderr=self.log.open("a"), env=self.env, cwd=LAB)
    def kill(self): self.process.send_signal(signal.SIGKILL); self.process.wait()
    def stop(self):
        if self.process.poll() is None: self.process.terminate(); self.process.wait(10)
    def lines(self, pattern): return [line for line in self.log.read_text().splitlines() if re.search(pattern, line)]
    def recoveries(self):
        found = []
        for path in sorted((self.state / "recoveries").glob("rec_*.json")):
            try: found.append(json.loads(path.read_text()))
            except (ValueError, FileNotFoundError): pass
        return found
    def command(self, *words, timeout=120):
        ran = subprocess.run([BIN, "--config", str(self.config), *words], capture_output=True, text=True, env=self.env, cwd=LAB, timeout=timeout)
        return ran.returncode, (ran.stdout + ran.stderr).strip()

def named(name): return [one for one in machines() if one["name"] == name]
def ready_points(name): return [one for one in points(name) if one.get("ready")]

def clean():
    """Removes what earlier lab tests made: machines named shop…, their points, disks and ports."""
    for port in vx("port", "list")["ports"]:
        if (port.get("name") or "").startswith("shop"): sh("vx", "port", "release", port["id"], check=False)
    for one in machines():
        if one["name"].startswith("shop"):
            sh("vx", "machine", "stop", one["id"], "--force", check=False)
            wait(f"{one['id']} to be removed", lambda: sh("vx", "machine", "remove", one["id"], check=False) is not None and
                 all(m["id"] != one["id"] for m in machines()), 60)
    for one in vx("point", "list")["points"]:
        if (one.get("labels") or {}).get("resurgo/machine", "").startswith("shop"): sh("vx", "point", "remove", one["id"], check=False)
    for one in vx("disk", "list", "--unused")["disks"]:
        name = one.get("name") or ""
        if name.startswith(("boot-shop", "data-shop", "rec_")): sh("vx", "disk", "remove", one["id"], check=False)
