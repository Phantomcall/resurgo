import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import type { Live } from "../src/live/connection.ts";
import { type Recovery, type Step, type StepTime, type Worker, recoveries, status } from "../src/live/contract.ts";
import { parseEvidence, worstFirst } from "../src/live/evidence.ts";
import { asItIs, blocked, byHand, clusterNow, ending, lostMemory, lostPower, needsPerson, isOff, serverOf, showing, silentFor, snapshotAge, switchedOn, timings } from "../src/live/view.ts";

const step = (name: StepTime["step"], at: number): StepTime => ({ step: name, at });
const recovery = (change: Partial<Recovery>): Recovery => ({
  id: "rec_1", machine: "shop", from: "worker-0", to: "worker-1", point: "pnt_1", result: "done", reason: null, may_retry: false, refused: false, called_off: false, restarted: false, heard: null, steps: [], ...change,
});

/** Copied from results/manual-2026-12-26-lifeline, and the next two from manual-2026-12-26-restore-fixes: what Lifeline really saved, with the fields
 * this page doesn't use. `restarted` is what it saves in its own test, `a_restart_that_virtax_does_not_notice_keeps_the_good_points`. */
const saved = JSON.parse(readFileSync(new URL("./recoveries.json", import.meta.url), "utf8")) as Record<string, unknown>;

test("reads every kind of recovery that Lifeline saves", () => {
  const all = recoveries(Object.values(saved), "recoveries");
  assert.deepEqual(all.map((r) => [r.machine, r.from, r.to, r.result, byHand(r)]), [
    ["shop-0", "worker-0", "worker-1", "done", false],
    ["shop-1", "worker-0", "worker-1", "done", false],
    ["shop", "worker-0", null, "failed", false],
    ["shop", "worker-0", "worker-1", "done", true],
    ["shop", "worker-0", null, "failed", true],
    ["nobody", null, null, "failed", true],
    ["nobody", null, null, "failed", true],
    ["shop", "worker-0", null, "failed", false],
    ["shop", "w0", null, "failed", false],
  ]);
  assert.match(all[2]!.reason!, /^cannot confirm that worker-0 is off/);
});

test("only a recovery that left a machine down is a failure", () => {
  const { cut, power_broken, refused, alive_again } = saved;
  const all = recoveries([cut, power_broken, refused, alive_again], "recoveries");
  assert.deepEqual(all.map(ending), ["back", "failed", "refused", "called off"]);
  assert.deepEqual(all.map(needsPerson), [false, true, false, false]);
  // Newer records have a field for it, and then the words don't matter.
  const [newer] = recoveries([{ ...(alive_again as object), called_off: true, reason: "the worker returned" }], "recoveries");
  assert.deepEqual([ending(newer!), needsPerson(newer!)], ["called off", false]);
  // The server is back, but Lifeline had already asked for its power to be cut: the machine was left there as well.
  const asked = "worker-0 is alive again, but Lifeline had asked for its power to be cut. Nothing was restored. If the power was cut, shop started again without its memory";
  const [cut_asked] = recoveries([{ ...(alive_again as object), called_off: false, cuts: { "worker-0": "2026-12-26T18:00:00Z" }, reason: asked }], "recoveries");
  assert.deepEqual([ending(cut_asked!), needsPerson(cut_asked!), ending({ ...cut_asked!, may_retry: false })], ["called off", false, "failed"]);
  // Without the field and in other words, or from an API that leaves these fields out, it is shown as a failure rather than hidden.
  assert.equal(ending({ ...all[3]!, reason: "the worker returned" }), "failed");
  const [bare] = recoveries([{ ...(alive_again as object), may_retry: undefined, refused: undefined }], "recoveries");
  assert.deepEqual([ending(bare!), needsPerson(bare!)], ["failed", true]);
});

test("a machine that restarted is not down, and waits for a person until something settles it", () => {
  const [lost, refused, by_hand] = recoveries([saved.restarted, saved.refused, saved.by_hand], "recoveries") as [Recovery, Recovery, Recovery];
  assert.deepEqual([ending(lost), needsPerson(lost)], ["restarted", true]);
  const at = lost.steps[0]!.at, later = (r: Recovery): Recovery => ({ ...r, machine: "shop", steps: r.steps.map((s) => ({ ...s, at: s.at - r.steps[0]!.at + at + 60_000 })) });
  assert.equal(lostMemory("shop", [lost])?.id, lost.id);
  assert.equal(lostMemory("mail", [lost]), null);
  assert.equal(lostMemory("shop", [later(refused), lost])?.id, lost.id, "a refused request changed nothing");
  assert.equal(lostMemory("shop", [later(by_hand), lost]), null, "it has its memory back");
  assert.equal(lostMemory("shop", [later({ ...by_hand, result: "running" }), lost]), null, "it is on its way");
  assert.equal(lostMemory("shop", [{ ...lost, may_retry: true }]), null, "someone took the label off, to go on without it");
});

test("a recovery without a result is an error, not one that never ends", () => {
  assert.throws(() => recoveries([{ ...(saved.cut as object), result: undefined }], "recoveries"), /recoveries\[0\]\.result should be one of running, done, failed, but it is nothing/);
});

test("silence is measured on the cluster's own clock", () => {
  const live: Live = { link: "live", status: null, recoveries: [], alerts: [], heardAt: 50_000, clockAhead: 0, problem: null };
  const w: Worker = { name: "worker-0", health: "alive", power: "on", last_heard_at: 10_000 };
  assert.equal(silentFor(w, { ...live, saidAt: 13_900 }), null);
  assert.equal(silentFor(w, { ...live, saidAt: 14_000 }), 4);
  assert.equal(silentFor({ ...w, health: "dead" }, { ...live, saidAt: 14_000 }), null);
  assert.equal(silentFor({ ...w, last_heard_at: null }, { ...live, saidAt: 14_000 }), null);
  const read = status({ machines: [], workers: [{ name: "a", health: "alive", power: "on" }, { name: "b", health: "alive", power: "on", last_heard_at: "2026-12-26T10:00:05.120Z" }] }, "status");
  assert.deepEqual(read.workers.map((w) => w.last_heard_at), [null, Date.parse("2026-12-26T10:00:05.120Z")]);
});

test("lost power counts at once, unless the server has only just answered", () => {
  const live: Live = { link: "live", status: null, recoveries: [], alerts: [], heardAt: 50_000, clockAhead: 0, problem: null, saidAt: 12_000 };
  const w: Worker = { name: "worker-0", health: "alive", power: "off", last_heard_at: 10_000 };
  assert.equal(lostPower(w, live), true);
  assert.equal(lostPower({ ...w, last_heard_at: 10_100 }, live), false, "it answers, so its power control is wrong");
  assert.equal(lostPower({ ...w, last_heard_at: null }, live), true, "nobody checks it, so its power is all we have");
  for (const other of [{ power: "on" }, { power: "unknown" }, { health: "dead" }] as const) assert.equal(lostPower({ ...w, ...other }, live), false);
  assert.equal(silentFor(w, { ...live, saidAt: 20_000 }), null, "one story and not two");
  assert.equal(asItIs(w, live).health, "dead");
  assert.equal(asItIs({ ...w, power: "on" }, live).health, "alive");
});

test("a dead server that someone has switched on again isn't one that was never off", () => {
  const steps = (...at: [Step, number][]) => at.map(([name, ms]) => step(name, ms));
  const off = recovery({ from: "worker-0", steps: steps(["suspected", 10_000], ["fencing", 12_000], ["choosing", 12_100]) });
  const w: Worker = { name: "worker-0", health: "dead", power: "on", last_heard_at: 1_000 };
  const at = (saidAt: number, recoveries: Recovery[]): Live => ({ link: "live", status: null, recoveries, alerts: [], heardAt: 99_000, clockAhead: 0, problem: null, saidAt });
  assert.equal(switchedOn(w, at(30_000, [off])), true, "it hasn't answered yet");
  assert.equal(switchedOn({ ...w, last_heard_at: null }, at(30_000, [off])), true);
  assert.equal(switchedOn({ ...w, last_heard_at: 29_500 }, at(30_000, [off])), true, "it answers, and virtax will see it soon");
  assert.equal(switchedOn({ ...w, last_heard_at: 25_000 }, at(30_000, [off])), false, "it was back, and has stopped answering again");
  for (const change of [{ power: "off" }, { power: "unknown" }, { health: "alive" }] as const) assert.equal(switchedOn({ ...w, ...change }, at(30_000, [off])), false);
  // Nobody ever made sure that it was off: only its network failed, or a restore by hand could do without.
  const again = recovery({ id: "rec_2", from: "worker-0", steps: steps(["suspected", 28_000], ["fencing", 30_000]) });
  const hand = recovery({ from: "worker-0", steps: steps(["fencing", 12_000], ["choosing", 12_100]) });
  for (const none of [[], [off, again], [hand], [{ ...off, from: "worker-1" }]]) assert.equal(switchedOn(w, at(30_000, none)), false);
});

test("a restore by hand has no dead server, so that step isn't listed", () => {
  const [hand] = recoveries([saved.by_hand], "recoveries");
  const { steps, total } = timings(hand!, 0);
  assert.deepEqual(steps.map((s) => s.step), ["fencing", "choosing", "retiring", "restoring", "rerouting", "done"]);
  assert.equal(steps[0]!.after, 0);
  assert.equal(total.toFixed(1), "18.3");
});

test("a step lasts until the next one begins", () => {
  const steps = [step("suspected", 8790), step("fencing", 10_790), step("choosing", 10_854), step("retiring", 10_870),
    step("restoring", 10_888), step("rerouting", 11_065), step("done", 11_170)];
  const view = timings(recovery({ steps }), 99_999);
  assert.equal(view.total, 2.38);
  assert.deepEqual(view.steps.map((s) => s.took), [2, 0.064, 0.016, 0.018, 0.177, 0.105, 0]);
  assert.ok(view.steps.every((s) => s.state === "finished"));
});

test("a running recovery counts up, and later steps wait", () => {
  const view = timings(recovery({ result: "running", steps: [step("suspected", 1000), step("fencing", 3000)] }), 3500);
  assert.equal(view.total, 2.5);
  assert.deepEqual(view.steps.slice(0, 3).map((s) => [s.state, s.took]), [["finished", 2], ["current", 0.5], ["waiting", null]]);
});

test("a failed recovery stops where it stopped", () => {
  const view = timings(recovery({ result: "failed", steps: [step("suspected", 1000), step("fencing", 3000)] }), 99_000);
  assert.deepEqual(view.steps[1], { step: "fencing", state: "stopped", after: 2, took: null });
  assert.equal(view.total, 2);
});

test("a recovery with no steps yet is not a crash", () => {
  assert.equal(timings(recovery({ result: "running" }), 1000).total, 0);
  assert.deepEqual(showing([recovery({})]), []);
});

test("shows every running recovery, or else the latest", () => {
  const old = recovery({ id: "old", steps: [step("suspected", 1)] });
  const last = recovery({ id: "last", steps: [step("suspected", 9)] });
  const a = recovery({ id: "a", result: "running", steps: [step("suspected", 5)] });
  const b = recovery({ id: "b", result: "running", steps: [step("suspected", 6)] });
  assert.deepEqual(showing([old, last]).map((r) => r.id), ["last"]);
  assert.deepEqual(showing([old, a, last, b]).map((r) => r.id), ["b", "a"]);
});

test("a machine that is on no server is a normal answer, and its latest recovery says where it was", () => {
  const read = status({ machines: [{ name: "shop", worker: null, state: "recovering", strict: false }], workers: [] }, "/v1/status");
  const shop = read.machines[0]!;
  assert.deepEqual([shop.worker, isOff(shop), isOff({ ...shop, state: "failed" })], [null, false, true]);
  // Two machines share this name and both may run, so nobody can say that it is off.
  const stopped = { ...shop, state: "unprotected" } as const, twin = { ...stopped, warning: "2 protected machines have this name" };
  assert.deepEqual([blocked(stopped), isOff(stopped), blocked(twin), isOff(twin)], [false, true, true, false]);
  assert.throws(() => status({ machines: [{ ...shop, worker: 5 }], workers: [] }, "/v1/status"), /machines\[0\]\.worker should be text/);

  const moving = recovery({ result: "running", steps: [step("suspected", 5), step("restoring", 8)] });
  assert.equal(serverOf(shop, []), null);
  assert.equal(serverOf(shop, [moving]), "worker-0", "it left there");
  assert.equal(serverOf(shop, [{ ...moving, result: "failed" }]), "worker-0", "it never got away");
  assert.equal(serverOf(shop, [{ ...moving, result: "done" }]), "worker-1", "it got there, and was stopped later");
  assert.equal(serverOf({ ...shop, worker: "worker-2" }, [moving]), "worker-2");
});

test("ages stop when contact is lost, and are never negative", () => {
  const live: Live = { link: "live", status: null, recoveries: [], alerts: [], heardAt: 5000, clockAhead: 0, problem: null };
  assert.equal(clusterNow(live, 9000), 9000);
  assert.equal(clusterNow({ ...live, link: "lost" }, 9000), 5000);
  const machine = { name: "m", worker: "w", state: "protected", last_ready_point: "p", last_ready_at: 6000, strict: false, warning: null } as const;
  assert.equal(snapshotAge(machine, 8500), 2.5);
  assert.equal(snapshotAge(machine, 5000), 0);
  assert.equal(snapshotAge({ ...machine, last_ready_at: null }, 5000), null);
});

test("reads the file the Rust report writes, with failures first", () => {
  const evidence = parseEvidence(JSON.parse(readFileSync(new URL("evidence.json", import.meta.url), "utf8")));
  assert.deepEqual(worstFirst(evidence.runs).map((r) => [r.run, r.result]), [["r-0002", "fail"], ["r-0003", "pass"], ["r-0001", "pass"]]);
  assert.equal(evidence.runs[1]?.first_good_answer_ms, null);
  assert.equal(evidence.runs[1]?.reasons[3], "There was no good answer within 60.0 s after the fault.");
  assert.deepEqual(evidence.runs[1]?.strange, ["Stored twice: write 3 of c1 at index 17."]);
  assert.deepEqual(evidence.runs[0]?.reasons, [null, null, null, null, null], "saved without them");
  assert.deepEqual(evidence.runs[0]?.timeline?.steps[1], { step: "fencing", after_ms: 10_790 });
  const [run] = evidence.runs, unknown = { counted_from: "2026-12-30T19:00:00Z", runs: [{ ...run, fault_at: "2026-12-31T10:00:00Z", timeline: { ...run!.timeline, from: null } }] };
  assert.equal(parseEvidence(unknown).runs[0]!.timeline!.from, null);
});
