import assert from "node:assert/strict";
import { test } from "node:test";
import type { Live } from "../src/live/connection.ts";
import type { Machine, Recovery, Worker } from "../src/live/contract.ts";
import { recorded, recording, script, together } from "../src/replay.ts";
import { Director, SLOTS, type View } from "../src/scene/director.ts";

const machine = (name: string, worker: string, change: Partial<Machine> = {}): Machine => ({
  name, worker, state: "protected", last_ready_point: "p", last_ready_at: 1000, strict: false, warning: null, ...change,
});
const alive = (name: string): Worker => ({ name, health: "alive", power: "on", last_heard_at: null });
const view = (machines: Machine[], workers: Worker[], change: Partial<Live> = {}): View => ({
  live: { link: "live", status: { machines, workers }, recoveries: [], alerts: [], heardAt: 0, clockAhead: 0, problem: null, ...change }, now: 5000, ages: true, down: false,
});
const lit = (blocks: number[][]) => blocks.flatMap((b, i) => (b[3] ? [`${Math.floor(i / SLOTS)}:${i % SLOTS}`] : []));

test("the recorded power cut: goes dark, crosses the pool, lights up with the same memory", () => {
  const film = recording(), director = new Director();
  const heads: string[] = [];
  let ghost = 0, before = -1, crossedDark = true, last;
  for (let t = 0; t < film.length; t += 1 / 60) {
    last = director.update({ live: film.live(t), now: film.now(t), ages: true, down: false }, 1 / 60);
    const { frame } = last;
    const shop = frame.pool.find((b) => b[0] === frame.blocks[0]![0] && b[3]);
    if (t < 8.9) assert.equal(frame.towers[0]!.power, 1);
    if (frame.ghosts.length) {
      ghost++;
      if (before < 0) before = frame.ghosts[0]!.block[1];
      crossedDark &&= frame.towers[0]!.power === 0 && frame.towers[0]!.ember < 1;
    } else if (shop) heads.push("");
  }
  assert.ok(ghost > 60, "the copy crosses slowly enough to see");
  assert.ok(crossedDark, "it never crosses while its old server may be running");
  const { frame, labels } = last!;
  assert.deepEqual(lit(frame.blocks).filter((p) => p.startsWith("1:")).sort(), ["1:0", "1:1", "1:2"]);
  assert.equal(film.unseen(1), null);
  assert.equal(film.unseen(5), "worker-0", "the power is gone, and virtax still calls it running");
  assert.equal(film.unseen(9.1), null);
  const shop = frame.blocks[SLOTS]!;
  assert.ok(shop[1] > before && shop[1] < before + 12, "its memory goes on from the snapshot");
  assert.equal(labels.find((l) => l.name === "shop-0")!.text, "Protected");
  assert.equal(labels.find((l) => l.name === "eye-0")!.text, "Down, no snapshot");
  assert.equal(frame.still, 0, "the rain falls again");
});

test("a machine without a snapshot has no reflection", () => {
  const { frame } = new Director().update(view([machine("a", "w0"), machine("b", "w0", { state: "unprotected", last_ready_at: null })], [alive("w0"), alive("w1")]), 0.016);
  assert.equal(lit(frame.blocks).length, 2);
  assert.deepEqual(lit(frame.pool), ["0:0"]);
});

test("protected machines sit at different heights, so each finds its place free on the other side", () => {
  const { frame } = new Director().update(view([machine("a", "w0"), machine("b", "w1"), machine("c", "w1")], [alive("w0"), alive("w1")]), 0.016);
  assert.deepEqual(lit(frame.blocks), ["0:0", "1:1", "1:2"]);
});

test("a server that isn't confirmed off keeps an ember, and its machine never crosses", () => {
  const steps = [{ step: "suspected" as const, at: 1000 }, { step: "fencing" as const, at: 3000 }];
  const failed: Recovery = { id: "r", machine: "a", from: "w0", to: null, point: null, result: "failed", reason: null, may_retry: false, refused: false, called_off: false, steps };
  const director = new Director();
  let last;
  for (let i = 0; i < 300; i++) {
    last = director.update(view([machine("a", "w0", { state: "failed" })], [{ name: "w0", health: "dead", power: "unknown", last_heard_at: null }, alive("w1")], { recoveries: [failed] }), 1 / 60);
    assert.equal(last.frame.ghosts.length, 0);
  }
  assert.equal(last!.frame.towers[0]!.ember, 1);
  assert.equal(last!.frame.still, 1);
  assert.deepEqual(lit(last!.frame.pool), ["0:0"], "its snapshot is still there");
});

test("fog rolls in when contact is lost, and nothing is called running", () => {
  const director = new Director(), now = view([machine("a", "w0")], [alive("w0")]);
  for (let i = 0; i < 300; i++) director.update(now, 1 / 60);
  assert.equal(director.update(now, 1 / 60).frame.fog, 0);
  let last;
  for (let i = 0; i < 300; i++) last = director.update(view([machine("a", "w0")], [alive("w0")], { link: "lost" }), 1 / 60);
  assert.equal(last!.frame.fog, 1);
  assert.deepEqual([...new Set(last!.labels.map((l) => l.text))].sort(), ["Not known", "Snapshot"]);
});

test("many servers and machines never overflow the picture", () => {
  const workers = Array.from({ length: 7 }, (_, i) => alive(`w${i}`));
  const machines = workers.flatMap((w, i) => Array.from({ length: 9 }, (_, n) => machine(`m${i}-${n}`, w.name)));
  const { frame } = new Director().update(view(machines, workers), 0.016);
  assert.equal(frame.towers.length, 4);
  assert.equal(frame.slots, SLOTS);
  assert.equal(frame.blocks.length, 24);
});

test("less motion means the same picture, at once", () => {
  const film = recording(), director = new Director();
  director.update({ live: film.live(0), now: film.now(0), ages: true, down: false }, 0.016, true);
  const { frame, labels } = director.update({ live: film.live(film.length), now: film.now(film.length), ages: true, down: false }, 0.016, true);
  assert.equal(frame.ghosts.length, 0);
  assert.equal(labels.find((l) => l.name === "shop-0")!.tower, 1);
});

test("a replay shows every step long enough to read, in order, with the real clock", () => {
  const film = script(recorded);
  const gaps = film.marks.slice(1).map((m, i) => m - film.marks[i]!);
  assert.ok(gaps.every((g) => g === 0 || g >= 1.09), gaps.join());
  assert.ok(gaps.every((g) => g <= 2.7));
  recorded[0]!.steps.forEach((s, i) => assert.ok(Math.abs(film.now(film.marks[i]!) - s.at) < 1));
  assert.equal(film.live(0).recoveries.length, 0);
  assert.deepEqual(film.live(film.length).recoveries.map((r) => r.result), ["done", "done"]);
});

test("a replay of a failure stops where it stopped", () => {
  const failed: Recovery = { ...recorded[0]!, to: null, result: "failed", steps: recorded[0]!.steps.slice(0, 2) };
  const film = script([failed], { workers: ["worker-1"] });
  const end = film.live(film.length);
  assert.equal(end.status!.machines[0]!.state, "failed");
  assert.deepEqual(end.status!.workers.map((w) => [w.name, w.health, w.power]), [["worker-0", "dead", "unknown"], ["worker-1", "alive", "on"]]);
});

test("a replay of a server that came back ends with everything where it was", () => {
  const off: Recovery = { ...recorded[0]!, to: null, result: "failed", may_retry: true, reason: "worker-0 is alive again, so its power was not cut and nothing was restored", steps: recorded[0]!.steps.slice(0, 2) };
  const film = script(together([off], off.id), { workers: ["worker-1"] });
  assert.equal(film.live(film.marks[1]! + 0.1).status!.workers[0]!.health, "dead");
  const end = film.live(film.length).status!;
  assert.deepEqual([end.machines[0]!.state, end.machines[0]!.worker, end.workers[0]!.health, end.workers[0]!.power], ["protected", "worker-0", "alive", "on"]);
  assert.deepEqual(together([{ ...off, refused: true }], off.id), []);
});

test("machines that lost the same server are replayed together", () => {
  const [first, second] = recorded as [Recovery, Recovery];
  const later = { ...first, id: "later", steps: first.steps.map((s) => ({ ...s, at: s.at + 3_600_000 })) };
  const asked = { ...first, id: "asked", steps: first.steps.slice(1) };
  assert.deepEqual(together([later, second, asked, first], "rec_0001").map((r) => r.id), ["rec_0001", "rec_0002"]);
  assert.deepEqual(together([later, second, asked, first], "asked").map((r) => r.id), ["asked"]);
  assert.deepEqual(together(recorded, "missing"), []);
});

test("a replayed restore by hand keeps both servers running", () => {
  const asked: Recovery = { ...recorded[0]!, steps: recorded[0]!.steps.slice(1) };
  const film = script([asked]), director = new Director();
  let last, crossed = false;
  for (let t = 0; t < film.length; t += 1 / 30) {
    last = director.update({ live: film.live(t), now: film.now(t), ages: false, down: false }, 1 / 30);
    crossed ||= last.frame.ghosts.length > 0;
    assert.ok(film.live(t).status!.workers.every((w) => w.health === "alive"));
  }
  assert.ok(crossed);
  assert.equal(last!.labels.find((l) => l.name === "shop-0")!.tower, 1);
});
