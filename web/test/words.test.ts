import assert from "node:assert/strict";
import { test } from "node:test";
import type { Live } from "../src/live/connection.ts";
import type { Machine, Recovery, Step, Worker } from "../src/live/contract.ts";
import { again, age, list, machineWords, snapshotWords, stepWords, tally, tell, workerWords } from "../src/words.ts";

const NOW = Date.parse("2026-12-30T10:00:00Z");
const machine = (name: string, change: Partial<Machine> = {}): Machine => ({
  name, worker: "worker-0", state: "protected", last_ready_point: "p", last_ready_at: NOW - 3000, strict: false, warning: null, ...change,
});
const worker = (name: string, change: Partial<Worker> = {}): Worker => ({ name, health: "alive", power: "on", last_heard_at: NOW - 900, ...change });
const dead: Partial<Worker> = { health: "dead", power: "unknown" };
const recovery = (steps: [Step, number][], change: Partial<Recovery> = {}): Recovery => ({
  id: "rec_1", machine: "shop", from: "worker-0", to: "worker-1", point: "p", result: "running", reason: null, may_retry: false, refused: false, called_off: false, restarted: false, heard: null, steps: steps.map(([step, ago]) => ({ step, at: NOW - ago })), ...change,
});
const live = (machines: Machine[], workers: Worker[], recoveries: Recovery[] = [], change: Partial<Live> = {}): Live => ({
  link: "live", status: { machines, workers }, recoveries, alerts: [], heardAt: NOW, clockAhead: 0, problem: null, ...change,
});
const two = [worker("worker-0"), worker("worker-1")];
const say = (l: Live) => tell(l, NOW, NOW);

test("says plainly when all is well, and names what can't be brought back", () => {
  const s = say(live([machine("shop"), machine("scratch", { state: "unprotected", last_ready_at: null })], two));
  assert.equal(s.head, "Everything is running.");
  assert.equal(s.detail, "shop has a copy in the pool. scratch has none, so it can’t be brought back.");
});

test("a late snapshot shows before virtax notices anything", () => {
  const s = say(live([machine("shop", { last_ready_at: NOW - 9000 })], two));
  assert.equal(s.head, "shop’s next snapshot is late.");
  assert.match(s.detail, /virtax still calls worker-0 alive/);
});

test("a server that stops answering shows before virtax notices, and before a late snapshot does", () => {
  const quiet = (name: string, ago = 5000) => worker(name, { last_heard_at: NOW - ago });
  const shop = machine("shop", { last_ready_at: NOW - 9000 });
  const one = live([shop, machine("scratch", { state: "unprotected" })], [quiet("worker-0"), worker("worker-1")]);
  assert.deepEqual([say(one).tone, say(one).head], ["calm", "worker-0 has stopped answering."]);
  assert.equal(say(one).detail, "virtax still calls it alive. If it is found dead too, Resurgo moves shop.");
  assert.deepEqual(workerWords(one.status!.workers[0]!, one), { mark: "wait", text: "No answer for 5 s" });
  assert.deepEqual(workerWords(one.status!.workers[1]!, one), { mark: "good", text: "Running" });

  assert.equal(say(live([shop], [worker("worker-0"), quiet("worker-1")])).detail, "virtax still calls it alive. No protected machine runs there.");
  assert.equal(say(live([shop], [quiet("worker-0"), quiet("worker-1")])).head, "No server answers Resurgo.");
  // One lost check is nothing, and an API that doesn't check says nothing either way.
  for (const w of [quiet("worker-0", 3500), worker("worker-0", { last_heard_at: null })]) {
    assert.equal(say(live([machine("shop")], [w, worker("worker-1")])).head, "Everything is running.");
  }
  // Once virtax has noticed, there is one story and not two.
  const down = live([machine("shop", { state: "recovering" })], [worker("worker-0", { ...dead, last_heard_at: NOW - 9000 }), worker("worker-1")], [recovery([["suspected", 500]])]);
  assert.equal(say(down).head, "worker-0 looks dead.");
  assert.equal(workerWords(down.status!.workers[0]!, down).text, "Dead, power not confirmed");
});

test("a power cut shows before virtax notices, and before the server counts as silent", () => {
  const off = (name: string) => worker(name, { power: "off", last_heard_at: NOW - 2500 });
  const shop = machine("shop", { last_ready_at: NOW - 9000 }), mail = machine("mail"), bare = machine("bare", { state: "unprotected", last_ready_at: null });
  const cut = live([shop, bare, machine("ledger", { worker: "worker-1" })], [off("worker-0"), worker("worker-1")]);
  assert.deepEqual([say(cut).tone, say(cut).head], ["alarm", "worker-0 has lost its power."]);
  assert.equal(say(cut).detail, "virtax hasn’t noticed, so it still calls the server running. The newest snapshot of shop is already in the pool.");
  assert.deepEqual(workerWords(cut.status!.workers[0]!, cut), { mark: "bad", text: "Power off" });

  const said = (machines: Machine[], workers: Worker[]) => say(live(machines, workers));
  assert.match(said([shop, mail], [off("worker-0"), worker("worker-1")]).detail, /The newest snapshots of shop and mail are already in the pool\.$/);
  assert.match(said([machine("shop", { last_ready_at: null })], [off("worker-0"), worker("worker-1")]).detail, /shop has no snapshot yet\.$/);
  assert.match(said([shop], [worker("worker-0"), off("worker-1")]).detail, /No protected machine runs there\.$/);
  assert.equal(said([shop], [off("worker-0"), off("worker-1")]).head, "worker-0 and worker-1 have lost their power.");
  // Its power control says off, but the server answers. One of the two is wrong, and nothing has died.
  assert.equal(said([mail], [worker("worker-0", { power: "off" }), worker("worker-1")]).head, "Everything is running.");
});

test("once a machine is back, the page says so, even while virtax still calls the dead server alive", () => {
  const off = (name: string) => worker(name, { power: "off", last_heard_at: NOW - 3000 }), shop = machine("shop", { worker: "worker-1", strict: true });
  const steps = (ago: number): [Step, number][] => [["suspected", ago + 2000], ["fencing", ago + 1990], ["choosing", ago + 1950], ["done", ago]];
  const back = (ago: number, change: Partial<Recovery> = {}) => recovery(steps(ago), { result: "done", heard: { writes: 53, differed: 0 }, ...change });
  const servers = [off("worker-0"), worker("worker-1")], head = (...l: Parameters<typeof live>) => say(live(...l)).head, cut = "worker-0 has lost its power.";
  const s = say(live([shop], servers, [back(500)]));
  assert.deepEqual([s.tone, s.head, s.offer, s.show?.id], ["back", "shop is back, with its memory.", "replay", "rec_1"]);
  assert.match(s.detail, /^It was back on worker-1 2\.0 seconds after worker-0 was found dead\. It was told again all 53 writes/);
  // That server is still news while one of its machines is there, and when it dies again later.
  assert.equal(head([shop, machine("mail")], servers, [back(500)]), cut);
  assert.equal(head([shop], servers, [back(90_000)]), cut);
  // Another power cut is news too, and so is one after a restore by hand.
  assert.equal(head([shop], [off("worker-0"), off("worker-1")], [back(500)]), "worker-1 has lost its power.");
  assert.equal(head([shop], servers, [recovery(steps(500).slice(1), { result: "done" })]), cut);
});

test("a server that is switched on again after a recovery isn't called dead with its power still on", () => {
  const done = recovery([["suspected", 30_000], ["fencing", 28_000], ["choosing", 27_900], ["done", 26_000]], { result: "done" });
  const l = live([machine("shop", { worker: "worker-1" })], [worker("worker-0", { ...dead, power: "on", last_heard_at: NOW - 40_000 }), worker("worker-1")], [done]);
  assert.deepEqual(workerWords(l.status!.workers[0]!, l), { mark: "wait", text: "Power is on again" });
  assert.deepEqual(workerWords(l.status!.workers[0]!, { ...l, recoveries: [] }), { mark: "bad", text: "Dead, power still on" });
});

test("two protected machines with one name need a look, and nobody reads that they don't run", () => {
  const shop = machine("shop", { worker: null, state: "unprotected", warning: "2 protected machines have this name, so Lifeline protects none of them. Next: rename all but one" });
  for (const others of [[], [machine("mail")]]) {
    const s = say(live([shop, ...others], two));
    assert.equal(s.head, "shop needs a look.");
    assert.equal(s.detail, "2 protected machines have this name, so Lifeline protects none of them. Next: rename all but one.");
  }
  assert.deepEqual(machineWords(shop, undefined, false, []), { mark: "wait", text: "Not protected, with a warning" });
  const full = say(live([machine("shop", { warning: "it would not come back if worker-0 died." }), shop], two));
  assert.match(full.detail, /^It would not come back if worker-0 died\.\n2 protected/);
});

test("a problem that several machines share is said once", () => {
  const strict = "strict mode covers one protected machine, and there are 2 (cart, shop), so no client gets a reply. Next: take the label resurgo/protect off all but one.";
  const Strict = strict.replace("s", "S"), full = (name: string) => `${name} would not come back if worker-0 died: no worker has room. Next: add a worker.`;
  const both = (cart: string, shop: string) => say(live([machine("cart", { warning: cart }), machine("shop", { warning: shop })], two));
  assert.deepEqual([both(strict, strict).head, both(strict, strict).detail], ["cart and shop need a look.", Strict]);
  assert.equal(both(strict, `${strict} ${full("shop")}`).detail, `${Strict}\n${full("shop")}`);
  assert.equal(both(`${strict} ${full("cart")}`, strict).detail, `${Strict}\n${full("cart")}`);
  assert.equal(both(`${strict} ${full("cart")}`, `${strict} ${full("shop")}`).detail, `${Strict}\n${full("cart")}\n${full("shop")}`);
  assert.equal(both(full("cart"), full("shop")).detail, `${full("cart")}\n${full("shop")}`, "the same advice for another problem stays");
});

test("a machine that has just come back isn't called late before its next snapshot is due", () => {
  const shop = machine("shop", { worker: "worker-1", last_ready_at: NOW - 15_000 }), w = worker("worker-1");
  const back = (ago: number) => [recovery([["suspected", ago + 2380], ["done", ago]], { result: "done" })];
  assert.equal(snapshotWords(shop, NOW, w, back(1000))!.text, "Snapshot 15 s old");
  assert.equal(snapshotWords(shop, NOW, w, back(9000))!.text, "Snapshot 15 s old, late");
  assert.equal(snapshotWords(shop, NOW, w, [])!.text, "Snapshot 15 s old, late");
  assert.deepEqual(snapshotWords(shop, NOW, w, [], false), { mark: "none", text: "Snapshot" }, "an age that nobody recorded is never shown");
});

test("follows a recovery from doubt to return", () => {
  const down = [worker("worker-0", dead), worker("worker-1")];
  const gone = machine("shop", { state: "recovering" });
  assert.equal(say(live([gone], down, [recovery([["suspected", 500]])])).head, "worker-0 looks dead.");
  assert.equal(say(live([gone], down, [recovery([["suspected", 2100], ["fencing", 100]])])).head, "worker-0 is dead.");
  assert.equal(say(live([gone], down, [recovery([["suspected", 2200], ["fencing", 200], ["choosing", 10]])])).head, "Bringing shop back.");
  const done = recovery([["suspected", 3380], ["fencing", 1380], ["done", 1000]], { result: "done" });
  const s = say(live([machine("shop", { worker: "worker-1" })], down, [done]));
  assert.equal(s.head, "shop is back, with its memory.");
  assert.match(s.detail, /^It was back on worker-1 2\.4 seconds after worker-0 was found dead\./);
  assert.equal(s.offer, "replay");
});

test("several machines are told as one story", () => {
  const steps: [Step, number][] = [["suspected", 2200], ["fencing", 200], ["choosing", 10]];
  const s = say(live([machine("shop", { state: "recovering" }), machine("mail", { state: "recovering" })], [worker("worker-0", dead), worker("worker-1")],
    [recovery(steps), recovery(steps, { id: "rec_2", machine: "mail" })]));
  assert.equal(s.head, "Bringing shop and mail back.");
});

test("a failed power-off says why nothing was started, and what to do", () => {
  const s = say(live([machine("shop", { state: "failed" })], [worker("worker-0", dead), worker("worker-1")],
    [recovery([["suspected", 9000], ["fencing", 7000]], { result: "failed", to: null, point: null, reason: "cannot confirm that worker-0 is off, so nothing was restored: `x` failed (exit status: 1): " })]));
  assert.equal(s.head, "shop was not restored.");
  assert.match(s.detail, /could not be confirmed off/);
  assert.equal(s.next, "Fix the power control of worker-0, then run this where Resurgo runs:");
  assert.equal(s.command, "resurgo restore shop");
  assert.match(s.reason!, /failed \(exit status: 1\)\.$/);
});

test("without any snapshot there is nothing to restore, so no command is offered", () => {
  const s = say(live([machine("shop", { state: "failed", last_ready_at: null })], [worker("worker-0", dead), worker("worker-1")],
    [recovery([["suspected", 9000], ["fencing", 7000], ["choosing", 6900]], { result: "failed", to: null, point: null })]));
  assert.match(s.next!, /^Start worker-0 again\. shop then starts without its memory/);
  assert.equal(s.command, undefined);
});

test("a restore by hand never says that a server died", () => {
  const during = say(live([machine("shop", { state: "recovering" })], two, [recovery([["fencing", 3000]], { to: null, point: null })]));
  assert.equal(during.head, "Restoring shop by hand.");
  assert.match(during.detail, /has to stop first/);
  const after = say(live([machine("shop", { worker: "worker-1" })], two, [recovery([["fencing", 19_300], ["choosing", 2000], ["done", 1000]], { result: "done" })]));
  assert.equal(after.head, "shop is back, with its memory.");
  assert.match(after.detail, /^It was restored by hand on worker-1, in 18\.3 seconds\./);
  assert.ok(![during, after].some((s) => /dead|gave up/.test(s.head + s.detail)));
});

test("the server that was to get the machine dies too: nobody reads that it starts there, and what to do is said", () => {
  const steps: [Step, number][] = [["suspected", 9000], ["fencing", 6500], ["choosing", 6400], ["retiring", 6390], ["restoring", 6300]];
  const shop = machine("shop", { worker: null, state: "recovering" }), off: Partial<Worker> = { health: "dead", power: "off", last_heard_at: NOW - 9000 };
  const unnoticed: Partial<Worker> = { power: "off", last_heard_at: NOW - 3000 }, on: Partial<Worker> = { ...off, power: "on" };
  const at = (zero: Partial<Worker>, one: Partial<Worker>, change: Partial<Recovery> = {}) => live([shop], [worker("worker-0", zero), worker("worker-1", one)], [recovery(steps, change)]);

  assert.match(say(at(off, {})).detail, /can start on worker-1\.$/);
  for (const one of [unnoticed, off]) {
    const s = say(at(off, one));
    assert.deepEqual([s.tone, s.head, s.detail], ["alarm", "No server is left for shop.", "worker-1 died too. Turn a server on, and Resurgo goes on by itself."]);
    assert.equal(stepWords(s.show!).restoring, "Start shop on a healthy server");
  }
  assert.equal(say(at(on, off)).detail, "worker-1 died too. worker-0 has power again. Resurgo goes on by itself as soon as virtax calls it alive.");
  const picks = say(at({}, off));
  assert.deepEqual([picks.head, picks.detail], ["Bringing shop back.", "worker-1 died too. Resurgo makes sure that it is off, and then starts the copy on another server."]);
  assert.equal(say(at({}, off, { to: "worker-0" })).detail, "worker-0 was off for certain, and it is on again. So the copy in the pool can start there.");

  const done = live([machine("shop")], [worker("worker-0"), worker("worker-1", off)], [recovery([...steps, ["rerouting", 2000], ["done", 1000]], { to: "worker-0", result: "done" })]);
  assert.equal(say(done).head, "shop is back, with its memory.");
  assert.match(say(done).detail, /^It was back on worker-0, 8\.0 seconds after that server was found dead\./);
});

test("a refused request changes nothing on the screen", () => {
  const failure = recovery([["suspected", 9000], ["fencing", 7000]], { result: "failed", to: null, point: null, reason: "cannot confirm that worker-0 is off" });
  const typo = recovery([["fencing", 1000]], { id: "rec_2", result: "failed", to: null, point: null, reason: "shop has no ready point pnt_typo", may_retry: true, refused: true });
  const stuck = live([machine("shop", { state: "failed" })], [worker("worker-0", dead), worker("worker-1")], [failure]);
  assert.deepEqual(say({ ...stuck, recoveries: [typo, failure] }), say(stuck));
  assert.deepEqual(say(live([machine("shop")], two, [typo])), say(live([machine("shop")], two)));
});

test("a server that came back in time is no failed recovery, and no promise that nothing was lost", () => {
  const off = (name: string, id: string) => recovery([["suspected", 12_000], ["fencing", 10_000]],
    { id, machine: name, result: "failed", to: null, point: null, may_retry: true, called_off: true, reason: "worker-0 is alive again" });
  const s = say(live([machine("shop"), machine("mail")], two, [off("shop", "rec_1"), off("mail", "rec_2")]));
  assert.deepEqual([s.tone, s.head], ["calm", "worker-0 is alive again."]);
  assert.equal(s.detail, "mail and shop stayed there, so nothing was moved. If only the network failed, nothing is lost. If worker-0 restarted, mail and shop started again without their memory.");
  assert.match(say(live([machine("shop")], two, [off("shop", "rec_1")])).detail, /If worker-0 restarted, shop started again without its memory\.$/);
  assert.equal(say(live([machine("shop", { last_ready_at: NOW - 9000 })], two, [off("shop", "rec_1")])).head, "shop’s next snapshot is late.");
});

test("a machine that restarted runs without its memory, so nobody reads that it is down or that a power-off failed", () => {
  const restart = (change: Partial<Recovery> = {}) => recovery([["suspected", 4000]], { result: "failed", to: null, restarted: true, ...change });
  const shop = machine("shop", { state: "failed", last_ready_at: NOW - 30_000 }), other = machine("mail", { worker: "worker-1" });
  const s = say(live([shop, other], two, [restart()]));
  assert.deepEqual([s.tone, s.head], ["alarm", "shop restarted and lost its memory."]);
  assert.equal(s.detail, "It runs on worker-0, but from the beginning. Its last good snapshot is kept, and no new ones are taken until you choose.");
  assert.match(s.next!, /^To go on like this, take the label `resurgo\/protect` off, .* To go back to that snapshot, without what shop did since, run this/);
  assert.deepEqual([s.command, s.show, s.last], ["resurgo restore shop", null, null]);
  assert.deepEqual(machineWords(shop, two[0], false, [restart()]), { mark: "bad", text: "Restarted, memory lost" });
  assert.deepEqual(machineWords(other, two[1], false, [restart()]), { mark: "good", text: "Protected" });

  const both = say(live([shop, machine("mail", { state: "failed" })], two, [restart(), restart({ id: "rec_2", machine: "mail" })]));
  assert.equal(both.head, "shop and mail restarted and lost their memory.");
  assert.match(both.next!, /without what the machine did since, run this for each of them/);

  // A server that is down matters more, and so does a machine that is.
  const down = [worker("worker-0", dead), worker("worker-1")];
  assert.equal(say(live([shop], down, [restart()])).head, "worker-0 is dead.");
  assert.equal(machineWords(shop, down[0], false, [restart()]).text, "Down");
  const stuck = recovery([["suspected", 9000], ["fencing", 7000]], { id: "rec_2", machine: "mail", result: "failed", to: null, point: null });
  assert.equal(say(live([shop, machine("mail", { state: "failed" })], two, [restart(), stuck])).head, "mail was not restored.");

  // Going back to the snapshot is a restore by hand like any other, and going on without it leaves nothing to say.
  const back = recovery([["fencing", 3000], ["done", 1000]], { id: "rec_2", result: "done" });
  assert.equal(say(live([machine("shop", { worker: "worker-1" })], two, [back, restart()])).head, "shop is back, with its memory.");
  assert.equal(say(live([machine("shop")], two, [restart({ may_retry: true })])).head, "Everything is running.");
});

test("an API that doesn't say that a machine restarted still shows Lifeline's own words, and claims nothing about power", () => {
  const reason = "shop started again on worker-0 without its memory. Its last good snapshot, p, is kept, and no new ones are taken";
  const s = say(live([machine("shop", { state: "failed" })], two, [recovery([["suspected", 4000]], { result: "failed", to: null, reason })]));
  assert.deepEqual([s.detail, s.command, s.reason], ["Resurgo stopped before it was back.", "resurgo restore shop", `${reason}.`]);
});

test("every step where a recovery can stop has its own explanation", () => {
  const steps: Step[] = ["fencing", "choosing", "retiring", "restoring", "rerouting"];
  const said = steps.map((_, n) => say(live([machine("shop", { state: "failed" })], two,
    [recovery([["suspected", 9000], ...steps.slice(0, n + 1).map((s, i): [Step, number] => [s, 8000 - i * 100])], { result: "failed" })])).detail);
  assert.equal(new Set(said).size, steps.length);
});

test("one server left is worth a warning, once the return has been read", () => {
  const old = recovery([["suspected", 200_000], ["done", 190_000]], { result: "done" });
  const s = say(live([machine("shop", { worker: "worker-1" })], [worker("worker-0", { ...dead, power: "off" }), worker("worker-1")], [old]));
  assert.equal(s.head, "Running on one server.");
  assert.equal(s.last?.id, "rec_1");
});

test("no news is never shown as good news", () => {
  assert.equal(say(live([machine("shop")], two, [], { link: "lost", heardAt: NOW - 70_000 })).head, "Lost contact with Resurgo.");
  assert.match(say(live([machine("shop")], two, [], { link: "lost", heardAt: NOW - 70_000 })).detail, /last news came 1 min ago/);
  const never = say({ ...live([], []), status: null, link: "lost", heardAt: null });
  assert.equal(never.head, "Can’t reach Resurgo.");
  assert.equal(never.offer, "recording");
});

test("an API without news is not called lost contact, and sends nobody to a tunnel", () => {
  const told = "cannot reach virtax at 10.77.0.10", lost = live([machine("shop")], two, [], { link: "lost", heardAt: NOW - 70_000, told });
  const s = say(lost), never = say({ ...lost, status: null, heardAt: null });
  assert.equal(s.head, "No fresh news from Resurgo.");
  assert.match(s.detail, /“cannot reach virtax at 10\.77\.0\.10\.” The last news came 1 min ago\.$/);
  assert.equal(never.head, "No news from Resurgo.");
  assert.match(never.detail, /“cannot reach virtax at 10\.77\.0\.10\.”$/);
  assert.deepEqual([s, never].map((x) => [x.tone, x.command, x.offer]), [["alarm", "resurgo status", null], ["alarm", "resurgo status", "recording"]]);
  assert.equal(say({ ...lost, link: "live" }).head, say(live([machine("shop")], two)).head, "one answer without news is no outage");
});

test("an answer in the wrong shape is named, not called lost contact", () => {
  const s = say(live([machine("shop")], two, [], { link: "lost", unreadable: true, problem: "The status API sent something unexpected: x." }));
  assert.equal(s.head, "Can’t read Resurgo’s answers.");
  assert.match(s.detail, /^The status API sent something unexpected: x\. /);
});

test("other states: nothing protected, a warning, all servers dead, a machine still stranded", () => {
  assert.equal(say(live([machine("a", { state: "unprotected", last_ready_at: null })], two)).command, "resurgo/protect=true");
  assert.equal(say(live([], two)).head, "Nothing is protected yet.");
  assert.deepEqual([say(live([machine("a", { warning: "Only 1 snapshot kept." })], two))].map((s) => [s.head, s.detail]), [["a needs a look.", "Only 1 snapshot kept."]]);
  assert.equal(say(live([machine("a")], [worker("worker-0", dead), worker("worker-1", dead)])).head, "Every server looks dead.");
  assert.equal(say(live([machine("a")], [worker("worker-0", dead), worker("worker-1")])).head, "worker-0 is dead.");
  assert.match(say(live([machine("a", { last_ready_at: null })], two)).detail, /waiting for a first snapshot/);
});

test("a machine that someone stopped is no alarm, and hides nothing about the others", () => {
  const off = machine("shop", { worker: null, state: "unprotected" }), mail = machine("mail", { worker: "worker-1" });
  assert.deepEqual(machineWords(off, undefined, false, []), { mark: "none", text: "Not running" });
  for (const machines of [[off, mail], [off]]) {
    const s = say(live(machines, two));
    assert.deepEqual([s.tone, s.head], ["calm", "shop is not running."]);
    assert.equal(s.detail, "Someone stopped it, or its program ended. Resurgo doesn’t start it again, and takes no snapshots of it until it runs.");
  }
  const both = say(live([off, { ...off, name: "batch" }], two));
  assert.deepEqual([both.head, both.detail], ["shop and batch are not running.", "Someone stopped them, or their programs ended. Resurgo doesn’t start them again, and takes no snapshots of them until they run."]);

  assert.equal(say(live([off, { ...mail, last_ready_at: NOW - 60_000 }], two)).head, "mail’s next snapshot is late.");
  const done = recovery([["suspected", 9000], ["done", 3000]], { result: "done" });
  assert.equal(say(live([{ ...off, worker: "worker-1", state: "protected" }], two, [done])).head, "shop is back, with its memory.");
  assert.equal(say(live([off], two, [done])).head, "shop is not running.", "it was stopped after it came back");
});

test("a machine that didn't start anywhere, or is gone after it lost its memory, is not said to run", () => {
  const down = [worker("worker-0", { ...dead, power: "off" }), worker("worker-1")], gone = machine("shop", { worker: null, state: "failed" });
  const failure = recovery([["suspected", 9000], ["fencing", 7000], ["choosing", 6000], ["retiring", 5900], ["restoring", 5800]], { result: "failed" });
  const s = say(live([gone], down, [failure]));
  assert.deepEqual([s.head, s.detail], ["shop was not restored.", "It didn’t start from the snapshots that Resurgo tried."]);
  assert.equal(machineWords(gone, undefined, false, [failure]).text, "Not restored");
  assert.equal(say(live([{ ...gone, state: "recovering" }], down, [{ ...failure, result: "running" }])).head, "Bringing shop back.");

  const restart = recovery([["suspected", 4000]], { result: "failed", to: null, restarted: true });
  const lost = say(live([gone], two, [restart]));
  assert.equal(lost.head, "shop restarted and lost its memory.");
  assert.match(lost.detail, /^It isn’t running now\. Its last good snapshot is kept/);
  assert.match(lost.next!, /^To go back to that snapshot, /, "there is no label to take off");
  assert.equal(machineWords(gone, two[0], false, [restart]).text, "Down");
});

test("lists and ages read naturally", () => {
  assert.equal(stepWords({ machine: "shop", from: null, to: null }).suspected, "The server does not answer any more");
  assert.deepEqual([list(["a"]), list(["a", "b"]), list(["a", "b", "c"]), list(["a", "b", "c", "d"])], ["a", "a and b", "a, b and c", "4 machines"]);
  assert.deepEqual([age(3.9), age(61), age(7300), age(200_000)], ["3 s", "1 min", "2 h", "2 days"]);
});

test("the headline over all recoveries counts them, and never hides a failure", () => {
  assert.deepEqual([tally(1, 1, 0), tally(2, 2, 0), tally(3, 3, 0)], ["One recovery, and it worked.", "Both recoveries worked.", "All 3 recoveries worked."]);
  assert.deepEqual([tally(1, 0, 1), tally(2, 0, 2), tally(3, 0, 3)], ["One recovery, and it failed.", "Both recoveries failed.", "All 3 recoveries failed."]);
  assert.deepEqual([tally(1, 0, 0), tally(3, 2, 0)], ["A recovery is running now.", "A recovery is running now."]);
  assert.deepEqual([tally(2, 1, 1), tally(2, 0, 1), tally(5, 3, 1)], ["1 of 2 recoveries failed.", "1 of 2 recoveries failed.", "1 of 5 recoveries failed."]);
});

test("strict mode says what became of the writes after the snapshot", () => {
  assert.equal(again({ writes: 1194, differed: 0 }), "It was told again all 1,194 writes after its last snapshot, and gave the same answers. Nothing is lost.");
  assert.equal(again({ writes: 1, differed: 0 }), "It was told again the one write after its last snapshot, and gave the same answer. Nothing is lost.");
  assert.equal(again({ writes: 0, differed: 0 }), "Nothing was written after its last snapshot, so nothing is lost.");
  assert.match(again({ writes: 9, differed: 2 }), /but answered 2 of them differently\. Some clients may know something that is not true\.$/);
  assert.match(again(null), /nothing that a client was told is lost/);
});
