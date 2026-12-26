import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import type { Live } from "../src/live/connection.ts";
import type { Recovery, StepTime } from "../src/live/contract.ts";
import { parseEvidence, worstFirst } from "../src/live/evidence.ts";
import { clusterNow, showing, snapshotAge, timings } from "../src/live/view.ts";

const step = (name: StepTime["step"], at: number): StepTime => ({ step: name, at });
const recovery = (change: Partial<Recovery>): Recovery => ({
  id: "rec_1", machine: "shop", from: "worker-0", to: "worker-1", point: "pnt_1", result: "done", steps: [], ...change,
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
  assert.deepEqual(evidence.runs[0]?.timeline?.steps[1], { step: "fencing", after_ms: 10_790 });
});
