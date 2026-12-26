"""One function for each test. Usage: tests.py <test> [number]. Results go to ~/lab/results/<test>-<time>/"""
import lab, os, sys, time, json, threading, shutil, random, http.client, subprocess, urllib.request
from lab import *

STEPS = ["fencing", "choosing", "retiring", "restoring", "rerouting"]

def eyes():
    """An unprotected machine on each worker, to ask for services by their internal name."""
    for worker in ("worker-0", "worker-1"):
        name = f"eye-{worker[-1]}"
        there = named(name)
        if not there: probe = Service(name, worker, protect=False).probe; probe.stop()
        elif "running" not in json.dumps(there[0]["phase"]).lower(): sh("vx", "machine", "start", there[0]["id"], "--wait", timeout=90)

def by_name(name, worker):
    code = f"import urllib.request as u;print(u.urlopen('http://{name}:8080/',timeout=3).read().decode())"
    return json.loads(sh("vx", "machine", "exec", named(f"eye-{worker[-1]}")[0]["id"], "--no-terminal", "--", "python3", "-c", code, timeout=20))

def on(machine): return machine.get("on") or machine.get("worker")
def running(name): return [one for one in named(name) if "running" in json.dumps(one["phase"]).lower()]

def load(service, clients, stop):
    def one():
        host, port = service.address.split(":")
        while not stop.is_set():
            try:
                link = http.client.HTTPConnection(host, int(port), timeout=2)
                for _ in range(200):
                    link.request("GET", "/"); link.getresponse().read(); service.asked = getattr(service, "asked", 0) + 1
                    if stop.is_set(): break
            except Exception: time.sleep(0.05)
    for _ in range(clients): threading.Thread(target=one, daemon=True).start()

def smooth(service, since, until, what, most=3.0):
    good = sorted((one for one in service.probe.good() if since <= one[1] <= until), key=lambda one: one[1])
    gap = max((b[1] - a[1] for a, b in zip(good, good[1:])), default=99)
    boots = {one[2]["boot"] for one in good}
    check(what, len(boots) == 1 and gap < most, f"{len(good)} answers, longest gap {gap:.2f} s, {most} allowed")

def gate2(count=200, every="5s", clients=8, churn=20):
    """L2 and L3: many snapshots under load, 3 left, captures still work."""
    s = Service("shop", "worker-0", churn=churn); life = Lifeline(every); stop = threading.Event(); load(s, clients, stop)
    begun = time.time(); most = 0; shown = 0
    while (made := len(life.lines("snapshot ready"))) < count:
        if life.process.poll() is not None: raise SystemExit("FAILED: Lifeline ended")
        most = max(most, len(points("shop")))
        if made >= shown + 25: shown = made; say(f"{made} snapshots, most points at once so far: {most}")
        time.sleep(1)
    took = time.time() - begun; life.stop(); stop.set()
    ms = [int(re.search(r"ms=(\d+)", line)[1]) for line in life.lines("snapshot ready")]
    quarter = max(1, len(ms) // 4)
    say("ms for a snapshot, by quarter (median, longest):", [(sorted(part)[len(part) // 2], max(part)) for part in (ms[i:i + quarter] for i in range(0, len(ms), quarter))])
    trouble = life.lines(r" WARN | ERROR "); skipped = [line for line in trouble if "skipped" in line]
    check(f"{count} snapshots without an error", not [line for line in trouble if line not in skipped], f"in {took:.0f} s, {len(trouble) - len(skipped)} warnings, {len(skipped)} skips logged, {getattr(s, 'asked', 0)} requests served")
    for line in trouble[:5]: say("   ", line[:300])
    check("never more than 5 points at once", most <= 5, most)
    smooth(s, begun, begun + took, "the service kept running")
    after = Lifeline("5s"); have = len(after.lines("snapshot ready")); wait("another snapshot", lambda: len(after.lines("snapshot ready")) > have, 30)
    time.sleep(1); left = ready_points("shop")
    check("a further capture works and exactly 3 points are left", len(points("shop")) == len(left) == 3, [one["id"] for one in left]); after.stop()
    return s

def gate2_fast(): gate2(200, "0s", 4)

def answers(s, cut, worker):
    """What the client saw around the cut, and whether the copy that answers now is the right one."""
    last, first = s.probe.outage(cut)
    lost = (last[2]["counter"] - first[2]["counter"]) / 10 + (first[1] - last[1])
    say(f"{s.name}: answers again {first[1] - cut:.1f} s after the cut. Counter {last[2]['counter']} before, {first[2]['counter']} after")
    check(f"{s.name}: same boot id and the counter goes on", first[2]["boot"] == last[2]["boot"] and 0 < first[2]["counter"], f"boot {last[2]['boot']} and {first[2]['boot']}")
    disk = first[2]["disk"]
    check(f"{s.name}: the second disk is from the same moment as the memory", isinstance(disk, int) and 0 <= first[2]["counter"] - disk <= 12, f"memory {first[2]['counter']}, disk {disk}")
    now = named(s.name)
    check(f"{s.name}: one copy, running on {worker}", len(now) == 1 and running(s.name) and on(now[0]) == worker, [(one["id"], one["phase"], on(one)) for one in now])
    inside = by_name(s.name, worker)
    check(f"{s.name}: its internal name leads to the new copy", inside["boot"] == first[2]["boot"] and inside["counter"] >= first[2]["counter"], inside)
    return first[1] - cut

def back_on(services, worker, life):
    """L8: the old worker comes back, and nothing of the old copy does."""
    power("on", worker); both_alive(); time.sleep(15)
    for s in services:
        now = named(s.name)
        check(f"{s.name}: still one copy after {worker} is back", len(now) == 1 and running(s.name) and on(now[0]) != worker, [(one["id"], one["phase"], on(one)) for one in now])
        a = wait("an answer", lambda: ask(s.address, 5), 30); time.sleep(0.5); b = wait("an answer", lambda: ask(s.address, 5), 30)
        check(f"{s.name}: still counting", b["counter"] > a["counter"] and a["boot"] == b["boot"], (a, b))

def done(life, count): return lambda: len([one for one in life.recoveries() if one["result"] == "done"]) >= count
def ended(life, count): return lambda: len([one for one in life.recoveries() if one["result"] != "running"]) >= count

def protected(*services, life):
    for s in services: wait(f"3 snapshots of {s.name}", lambda: len(ready_points(s.name)) >= 3, 60)

def cut(cycles=2, many=2):
    """L4 to L8: a real power cut, with several machines on the worker."""
    eyes(); services = [Service(f"shop-{n}", "worker-0", churn=5) for n in range(many)]; life = Lifeline("5s"); worker = "worker-0"; times = []
    for cycle in range(cycles):
        both_alive(); protected(*services, life=life); time.sleep(16 if cycle == 0 else random.uniform(0, 5)); have = len(life.recoveries())
        when = time.time(); power("off", worker); say(f"POWER CUT on {worker}")
        wait("the recoveries to end", ended(life, have + many), 90); time.sleep(1.5)
        for one in life.recoveries()[have:]: check(f"{one['machine']}: {one['id']} is done", one["result"] == "done", one.get("reason") or f"from {one['from']} to {one['to']}")
        for s in services: times.append(answers(s, when, other(worker)))
        back_on(services, worker, life); worker = other(worker); eyes()
    say("seconds from cut to answer:", " ".join(f"{one:.1f}" for one in times)); life.stop()

LASTS = {"fencing": 0.05, "choosing": 0, "retiring": 0.02, "restoring": 0.9, "rerouting": 1.5}  # about how long each step takes, in seconds

def catch(path, step, limit=60):
    """Returns the moment this step is saved. Some last only a few milliseconds, so this looks without a pause."""
    end = time.time() + limit; seen = None
    while time.time() < end:
        try: now = os.stat(path).st_ino, os.stat(path).st_mtime_ns
        except FileNotFoundError: time.sleep(0.0005); continue
        if now == seen: continue
        seen = now
        try: at = json.loads(path.read_text())["steps"][-1]["step"]
        except (ValueError, FileNotFoundError): continue
        if at == step: return
    raise SystemExit(f"FAILED: never saw the step {step}")

def kill(rounds=1):
    """L9: Lifeline is killed at each step of a recovery and started again."""
    eyes(); s = Service("shop", "worker-0"); life = Lifeline("5s"); worker = "worker-0"
    for step in ["suspected", *STEPS] * rounds:
        both_alive(); protected(s, life=life); time.sleep(16 if step == "suspected" else random.uniform(0, 4)); have = len(life.recoveries()); lines = len(life.lines("suspected: "))
        when = time.time(); power("off", worker); say(f"POWER CUT on {worker}, Lifeline is to be killed at {step}")
        if step == "suspected": wait("the suspicion", lambda: len(life.lines("suspected: ")) > lines, 40, 0.01)
        else: catch(life.state / f"recoveries/rec_{have + 1:04}.json", step)
        pause = random.uniform(0, LASTS.get(step, 0.3)); time.sleep(pause); life.kill()
        at = life.recoveries()[have:]; say(f"Lifeline killed {pause:.2f} s into it, at {at[0]['steps'][-1]['step'] if at else 'no recovery yet'}")
        time.sleep(1); life.start(); wait("the recovery to end", ended(life, have + 1), 90); time.sleep(1.5)
        one = life.recoveries()[-1]
        check(f"killed at {step}: {one['id']} is done", one["result"] == "done" and len(life.recoveries()) == have + 1, one.get("reason") or [step["step"] for step in one["steps"]])
        answers(s, when, other(worker)); back_on([s], worker, life); worker = other(worker); eyes()
    life.stop()

def calm():
    """L4: a 2-second network blip and a restart of ctl-0 trigger nothing."""
    s = Service("shop", "worker-0"); life = Lifeline("5s"); protected(s, life=life); time.sleep(16)
    for tap in ("tap20", "tap21", "tap20"):
        sh("sudo", "ip", "link", "set", tap, "down"); time.sleep(2); sh("sudo", "ip", "link", "set", tap, "up"); say(f"2-second blip on {tap}"); time.sleep(14)
    check("no recovery after three blips", not life.recoveries(), life.lines("suspected|false alarm|ALERT"))
    begun = time.time(); power("off", "ctl-0"); time.sleep(1); power("on", "ctl-0"); say("ctl-0 restarted")
    wait("virtax to answer again", workers, 180, 1); say(f"virtax answers again after {time.time() - begun:.0f} s"); both_alive(); have = len(life.lines("snapshot ready"))
    wait("snapshots to go on", lambda: len(life.lines("snapshot ready")) > have + 1, 90); time.sleep(20)
    check("no recovery after a restart of ctl-0", not life.recoveries() and power("status", "worker-0") == power("status", "worker-1") == "on", set(workers().items()))
    for line in life.lines(" WARN | ERROR "): say("   ", line[:220])
    smooth(s, begun - 60, time.time(), "the same copy still runs", 120); life.stop()

def broken():
    """L5: when power control does not work, nothing is restored and an alert appears."""
    eyes(); s = Service("shop", "worker-0")
    life = Lifeline("5s", off="echo cannot; exit 1", status="echo unknown"); protected(s, life=life); time.sleep(16)
    power("off", "worker-0"); say("POWER CUT on worker-0, and Lifeline's power control is broken")
    wait("the recovery to end", ended(life, 1), 90); one = life.recoveries()[0]
    check("nothing was restored", one["result"] == "failed" and len(named("shop")) == 1 and not ask_safe(s), one["reason"])
    check("an alert appeared", life.lines("ALERT: recovery failed"), life.lines("ALERT")[-1][:200])
    code, said = life.command("status"); say(said)
    life.stop(); fixed = Lifeline("5s"); time.sleep(3); code, said = fixed.command("restore", "shop", timeout=120); say(said)
    check("restored by hand once power control works", code == 0 and running("shop") and on(running("shop")[0]) == "worker-1", code)
    back_on([s], "worker-0", fixed); fixed.stop()

class Writers:
    """Clients that write numbered records one by one, and repeat a write until it is confirmed."""
    def __init__(self, address, count, name="w"):
        self.name = name; self.confirmed = []; self.on = True; self.address = address
        for n in range(count): threading.Thread(target=self.one, args=(n,), daemon=True).start()
    def one(self, n):
        host, port = self.address.split(":"); link = None; seq = 0; first = time.time()
        while self.on:
            try:
                if link is None: link = http.client.HTTPConnection(host, int(port), timeout=5)
                link.request("POST", "/write", body=f"{self.name}{n}:{seq}"); answer = link.getresponse(); answer.read()
                if answer.status != 200: raise OSError(answer.status)
                self.confirmed.append((n, seq, first, time.time())); seq += 1; first = time.time()
            except Exception:
                if link: link.close()
                link = None; time.sleep(0.05)
    def between(self, since, until): return [one for one in self.confirmed if since <= one[3] < until]

def delays(writers, since, until, what):
    ms = sorted((done - first) * 1000 for _, _, first, done in writers.between(since, until))
    if ms: say(f"{what}: {len(ms) / (until - since):.0f} writes a second, reply after {ms[len(ms) // 2]:.0f} ms (median), {ms[len(ms) * 95 // 100]:.0f} ms (95%), {ms[-1]:.0f} ms (longest)")
    else: say(f"{what}: no write was confirmed")

def whole_log(s):
    """Every write the service remembers, asked for directly and not through the proxy."""
    begun = time.time(); tries = []
    def get():
        tries.append(1); return json.loads(urllib.request.urlopen(f"http://{s.address}/log", timeout=20).read())
    log = wait("the service's log", get, 90); say(f"the log has {len(log)} writes, read in {time.time() - begun:.1f} s, {len(tries)} tries"); return set(log)

def strict_free(): strict(1, 8, free=True)

def strict(cycles=1, clients=8, free=False):
    """L10: no confirmed write is lost in a power cut, with a stand-in for the strict proxy."""
    eyes(); s = Service("shop", "worker-0"); plain = Writers(s.address, clients, "plain"); time.sleep(5); delays(plain, time.time() - 4, time.time(), "without snapshots or proxy"); plain.on = False
    proxy = subprocess.Popen([sys.executable, str(LAB / "sproxy.py"), s.address, *(["free"] if free else [])]); time.sleep(0.5)
    life = Lifeline("5s", strict=True); writers = Writers("127.0.0.1:7701", clients, "strict"); worker = "worker-0"; time.sleep(18)
    try:
        for cycle in range(cycles):
            both_alive(); time.sleep(random.uniform(0, 1)); now = time.time(); delays(writers, now - 8, now, "strict mode")
            have = len(life.recoveries()); when = time.time(); power("off", worker); say(f"POWER CUT on {worker}, {len(writers.confirmed)} writes confirmed so far")
            wait("the recovery to end", ended(life, have + 1), 90); one = life.recoveries()[-1]; check(f"{one['id']} is done", one["result"] == "done", one.get("reason"))
            wait("a confirmed write", lambda: writers.between(when + 1, time.time()), 60, 0.1); again = min(one[3] for one in writers.between(when + 1, time.time())); say(f"writes are confirmed again {again - when:.1f} s after the cut")
            time.sleep(5); sure = list(writers.confirmed); log = whole_log(s)
            lost = [one for one in sure if f"strict{one[0]}:{one[1]}" not in log]
            
            if free: check("the check notices lost writes: without holding replies, some are lost", lost, f"{len(lost)} of {len(sure)} lost"); return
            check("no confirmed write is lost", not lost and len(sure) > 50, f"{len(lost)} of {len(sure)} lost {lost[:3]}")
            asks = [one for one in s.probe.seen if now - 8 <= one[0] < now]; say(f"requests past the proxy, before the cut: {sum(1 for one in asks if one[2])} of {len(asks)} answered within 1 s")
            back_on([s], worker, life); worker = other(worker)
        for line in life.lines("ALERT"): say("   ", line[:200])
    finally: writers.on = False; proxy.kill(); life.stop()

def linger(clients=8, *waits):
    """An experiment, with a special build: how long to wait after the first held reply."""
    s = Service("shop", "worker-0"); proxy = subprocess.Popen([sys.executable, str(LAB / "sproxy.py"), s.address]); time.sleep(0.5); writers = Writers("127.0.0.1:7701", clients)
    try:
        for ms in waits or (0, 25, 50, 100, 200, 400):
            life = Lifeline("5s", strict=True, env={"LINGER_MS": str(ms)}); time.sleep(3); a = time.time(); before = len(life.lines("snapshot ready")); time.sleep(8); delays(writers, a, time.time(), f"{clients} clients, wait {ms:3} ms"); say(f"   {(len(life.lines('snapshot ready')) - before) / 8:.1f} snapshots a second"); life.stop()
    finally: writers.on = False; proxy.kill()

def ask_safe(s):
    try: return ask(s.address)
    except Exception: return None

def label():
    """L1: the label starts and stops snapshots."""
    s = Service("shop", "worker-0", protect=False); life = Lifeline("5s"); time.sleep(6)
    check("no snapshots without the label", not points("shop"))
    begun = time.time(); sh("vx", "machine", "update", s.id, "--label", "resurgo/protect=true"); wait("a snapshot", lambda: ready_points("shop"), 20, 0.1)
    check("the label starts snapshots within 10 s", time.time() - begun < 10, f"{time.time() - begun:.1f} s"); time.sleep(6)
    sh("vx", "machine", "update", s.id, "--no-labels"); time.sleep(2); have = len(life.lines("snapshot ready")); time.sleep(12)
    check("no more snapshots once it is taken off", len(life.lines("snapshot ready")) == have, life.lines("snapshots stopped")); life.stop()

def byhand():
    """L12: any kept point, with Lifeline running and without."""
    eyes(); s = Service("shop", "worker-0"); life = Lifeline("5s"); protected(s, life=life)
    old = min(ready_points("shop"), key=lambda one: str(one.get("made"))); before = ask(s.address); begun = time.time()
    code, said = life.command("restore", "shop"); say(said); after = ask(s.address)
    check("restore with Lifeline running", code == 0 and after["boot"] == before["boot"] and len(named("shop")) == 1, f"{time.time() - begun:.0f} s, counter {before['counter']} to {after['counter']}, on {on(named('shop')[0])}")
    protected(s, life=life); life.stop(); kept = sorted(ready_points("shop"), key=lambda one: str(one.get("made"))); before = ask(s.address)
    code, said = life.command("restore", "shop", "--point", kept[0]["id"]); say(said[-600:]); after = ask(s.address)
    check("restore of the oldest kept point without Lifeline running", code == 0 and kept[0]["id"] in said and after["boot"] == before["boot"] and after["counter"] < before["counter"] and len(named("shop")) == 1, f"counter {before['counter']} to {after['counter']}, on {on(named('shop')[0])}")
    code, said = life.command("restore", "shop", "--point", "pnt_nothing"); check("a point that is not there is refused, and the machine runs on", code == 1 and running("shop") and ask(s.address), said[-300:])
    code, said = life.command("restore", "nobody"); check("a machine that is not there is refused", code == 1, said[-300:])
    code, said = life.command("status"); say(said)

if __name__ == "__main__":
    test = sys.argv[1]; lab.OUT = LAB / "results" / f"{test}-{time.strftime('%H%M%S')}"; lab.OUT.mkdir(parents=True)
    shutil.rmtree(LAB / "state", ignore_errors=True)
    try:
        both_alive(); clean(); globals()[test](*map(int, sys.argv[2:]))
    except (SystemExit, Exception) as error: check("the test ran to its end", False, repr(error))
    finally:
        sh("pkill", "-x", "resurgo", check=False)
        if (LAB / "state/recoveries").exists(): shutil.copytree(LAB / "state/recoveries", lab.OUT / "recoveries")
    bad = [one for one in RESULTS if not one[1]]; say(f"{test}: {len(RESULTS) - len(bad)} of {len(RESULTS)} checks passed"); sys.exit(bool(bad))
