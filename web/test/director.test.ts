import assert from "node:assert/strict";
import { test } from "node:test";
import type { Live } from "../src/live/connection.ts";
import type { Machine, Recovery, Worker } from "../src/live/contract.ts";
import { recorded, recording, script, together } from "../src/replay.ts";
import { Director, SLOTS, type View } from "../src/scene/director.ts";

const machine = (name: string, worker: string | null, change: Partial<Machine> = {}): Machine => ({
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
  const failed: Recovery = { id: "r", machine: "a", from: "w0", to: null, point: null, result: "failed", reason: null, may_retry: false, refused: false, called_off: false, restarted: false, steps };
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

test("a machine that restarted keeps running, with other windows than its reflection until it has its memory back", () => {
  const lost: Recovery = { ...recorded[0]!, machine: "a", from: "w0", to: null, result: "failed", restarted: true, steps: [{ step: "suspected", at: 4000 }] };
  const back = (to: string): Recovery => ({ ...recorded[0]!, id: "rec_2", machine: "a", from: "w0", to, steps: [{ step: "fencing", at: 5000 }, { step: "done", at: 6000 }] });
  const servers = [alive("w0"), alive("w1")];
  const see = (director: Director, change: Partial<Machine>, records: Recovery[]) => {
    let last;
    for (let i = 0; i < 300; i++) last = director.update(view([machine("a", "w0", change)], servers, { recoveries: records }), 1 / 60);
    const { frame, labels } = last!, tower = change.worker === "w1" ? SLOTS : 0;
    return { frame, text: labels.find((l) => l.name === "a")!.text, windows: frame.blocks[tower]![0], reflection: frame.pool[tower]![0] };
  };
  const begin = () => {
    const director = new Director(), before = see(director, {}, []);
    assert.equal(before.windows, before.reflection);
    const after = see(director, { state: "failed" }, [lost]);
    assert.equal(after.text, "Restarted, memory lost");
    assert.equal(after.frame.still, 0, "it isn't down, so the rain falls");
    assert.equal(after.frame.blocks[0]![2], 1, "its windows are lit");
    assert.equal(after.reflection, before.windows, "the snapshot is the old memory");
    assert.notEqual(after.windows, before.windows);
    return { director, before, after };
  };
  for (const to of ["w1", "w0"]) {
    const { director, before } = begin(), now = see(director, { worker: to }, [back(to), lost]);
    assert.deepEqual([now.windows, now.reflection], [before.windows, before.windows], `back on ${to}`);
  }
  // Someone goes on without the old memory: the next snapshot is of the new one.
  const { director, after } = begin(), on = see(director, { last_ready_at: 9000 }, [{ ...lost, may_retry: true }]);
  assert.deepEqual([on.windows, on.reflection, on.text], [after.windows, after.windows, "Protected"]);
});

test("a machine that is on no server stays where it was, dark, with its snapshot in the pool", () => {
  const steps = [{ step: "suspected" as const, at: 1000 }, { step: "retiring" as const, at: 3000 }];
  const moving: Recovery = { ...recorded[0]!, machine: "a", from: "w0", to: "w1", result: "running", steps };
  const servers: Worker[] = [{ ...alive("w0"), health: "dead", power: "off" }, alive("w1")];
  const run = (director: Director, m: Machine, records: Recovery[], workers = servers, seconds = 5) => {
    let last, crossed = 0, bright = 0;
    for (let i = 0; i < seconds * 60; i++) {
      last = director.update(view([m], workers, { recoveries: records }), 1 / 60);
      crossed += last.frame.ghosts.length;
      bright = Math.max(bright, last.frame.blocks[0]![2]);
    }
    return { ...last!, crossed, bright, says: last!.labels.find((l) => l.name === "a")?.text };
  };
  // In a normal recovery: between its old copy and its new one.
  const director = new Director();
  run(director, machine("a", "w0"), [], [alive("w0"), alive("w1")]);
  const between = run(director, machine("a", null, { state: "recovering" }), [moving]);
  assert.deepEqual([lit(between.frame.blocks), between.crossed], [["0:0"], 0]);
  const restoring = { ...moving, steps: [...steps, { step: "restoring" as const, at: 3100 }] };
  assert.deepEqual(lit(run(director, machine("a", null, { state: "recovering" }), [restoring]).frame.blocks), ["1:0"], "it crosses before the new copy is there");

  // It doesn't start there. The page may be opened only now, and must show the machine all the same.
  const failed: Recovery = { ...restoring, result: "failed" }, gone = machine("a", null, { state: "failed" });
  for (const d of [director, new Director()]) for (const workers of [servers, [alive("w0"), alive("w1")]]) {
    const { frame, says, bright } = run(d, gone, [failed], workers);
    assert.deepEqual([lit(frame.blocks), lit(frame.pool), says], [["0:0"], ["0:0"], "Not restored"]);
    assert.deepEqual([bright, frame.still], [0, 1], "nothing of it runs, also when its old server is back");
  }

  // It lost its memory, and then its record went too: that is down, not running without its memory.
  const lost: Recovery = { ...moving, to: null, result: "failed", restarted: true };
  const { frame, says } = run(new Director(), gone, [lost], [alive("w0"), alive("w1")]);
  assert.deepEqual([frame.blocks[0]![2], frame.still, says], [0, 1, "Down"]);

  // Someone stops it, and starts it again on the other server.
  const calm = new Director(), up = [alive("w0"), alive("w1")];
  run(calm, machine("a", "w0"), [], up);
  const stopped = run(calm, machine("a", null, { state: "unprotected" }), [], up);
  assert.deepEqual([stopped.frame.blocks[0]![2], lit(stopped.frame.pool), stopped.says, stopped.frame.still], [0, ["0:0"], "Not running", 0]);
  const again = run(calm, machine("a", "w1"), [], up);
  assert.deepEqual([lit(again.frame.blocks), again.frame.blocks[SLOTS]![2], again.says], [["1:0"], 1, "Protected"]);
  assert.deepEqual(lit(run(new Director(), machine("a", null, { state: "unprotected" }), [], up, 1).frame.blocks), [], "nobody knows where it was");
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
  // The machine's next snapshot shows that the server had restarted. That is no part of the replay, and has none of its own.
  const lost: Recovery = { ...off, id: "lost", may_retry: false, restarted: true, steps: [{ step: "suspected", at: off.steps[0]!.at + 9000 }] };
  assert.deepEqual([together([lost, off], off.id).map((r) => r.id), together([lost, off], "lost")], [[off.id], []]);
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
