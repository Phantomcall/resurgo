import assert from "node:assert/strict";
import { test } from "node:test";
import { HOMES, type State, apply, copy, facelets, play, same, solved } from "../src/cube/cube.ts";
import { Director, HOVER, SAVE_EVERY, formation, shape, way } from "../src/cube/director.ts";
import { type Facts, facts } from "../src/cube/follow.ts";
import { FORMATIONS } from "../src/cube/formations.ts";
import { TONES } from "../src/cube/scene.ts";
import type { Live } from "../src/live/connection.ts";
import type { Machine, Recovery, Step, Worker } from "../src/live/contract.ts";
import { recording, script } from "../src/replay.ts";

const FRAME = 1 / 60;
const T = Date.parse("2026-12-27T12:00:00Z");

const machine = (change: Partial<Machine> = {}): Machine => ({ name: "shop", worker: "worker-0", state: "protected", last_ready_point: "pnt_1", last_ready_at: T - 2000, strict: false, warning: null, ...change });
const worker = (name: string, change: Partial<Worker> = {}): Worker => ({ name, health: "alive", power: "on", last_heard_at: T, ...change });
const recovery = (steps: Step[], change: Partial<Recovery> = {}): Recovery => ({ id: "rec_1", machine: "shop", from: "worker-0", to: "worker-1", point: "pnt_1", result: "running", reason: null, may_retry: false, refused: false, called_off: false, restarted: false, heard: null, steps: steps.map((step, n) => ({ step, at: T - 9000 + n * 1000 })), ...change });
const live = (machines: Machine[], workers: Worker[], recoveries: Recovery[] = [], change: Partial<Live> = {}): Live => ({ link: "live", status: { machines, workers }, recoveries, alerts: [], heardAt: T, clockAhead: 0, saidAt: T, problem: null, ...change });
const read = (l: Live) => facts({ live: l, now: T, ages: true, down: false });
const two = [worker("worker-0"), worker("worker-1")];

/** What the cube is told, without a cluster. */
const told = (power: Facts["power"], saved: number | null, whole = true): Facts => ({ known: true, power, saved, whole, top: null, low: null });
const run = (d: Director, seconds: number, now: (t: number) => Facts, each: (t: number) => void = () => {}) => { for (let t = 0; t < seconds; t += FRAME) { d.update(now(t), FRAME); each(t); } };

/** Every sticker has the same colour. The middle of a side can turn in place, and nobody sees that. */
const looks = (a: State, b: State) => facelets(a) === facelets(b);
/** Random, but the same every time. */
const dice = (seed: number) => () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };

test("twelve different formations, and real turns lead from any of them to any other", () => {
  const all = [solved(), ...FORMATIONS.map((_, n) => shape(n))];
  all.forEach((a, i) => all.forEach((b, j) => {
    assert.equal(looks(a, b), i === j);
    assert.ok(looks(play(a, way(i - 1, j - 1)), b), `from ${i - 1} to ${j - 1}`);
  }));
});

test("the colours show every formation, on every side you get to see", () => {
  const night = Object.fromEntries([..."RLUDFB"].map((side, n) => [side, TONES[n]![0]]));
  const day = { R: "window", U: "window", L: "amethyst", F: "amethyst", D: "ink", B: "ink" }; // see daySide in shaders.ts
  for (const [mode, colour] of Object.entries<Record<string, string>>({ night, day })) FORMATIONS.forEach(({ name }, n) => {
    const tiles = facelets(shape(n));
    [..."URFDLB"].forEach((side, i) => {
      const face = [...tiles.slice(i * 9, i * 9 + 9)], colours = new Set(face.map((s) => colour[s]));
      if (side !== "D" && new Set(face).size > 1) assert.ok(colours.size > 1, `${name}, side ${side}, by ${mode}`); // D looks at the water
    });
  });
});

test("a new formation every 15 seconds, however often snapshots come", () => {
  for (const every of [1, 5, 15]) {
    const d = new Director(), changes: number[] = [];
    let seen = -1;
    run(d, 600, (t) => told("on", T + 1000 + Math.floor(t / every) * every * 1000), (t) => { if (d.saved.index !== seen) { seen = d.saved.index; changes.push(t); } });
    assert.ok(Math.abs(changes.length - 600 / SAVE_EVERY) <= 2, `${changes.length} changes with a snapshot every ${every} s`);
  }
});

test("no new snapshots, no new formation", () => {
  const d = new Director();
  run(d, 5, () => told("on", T));
  const before = d.saved.index;
  run(d, 120, () => told("on", T));
  assert.equal(d.saved.index, before);
  assert.equal(before, formation(T));
});

test("after any power cut the cube comes back exactly as its newest snapshot", () => {
  const random = dice(20261227);
  let turning = 0;
  for (let round = 0; round < 300; round++) {
    const d = new Director();
    let clock = T + random() * 1e6, saved = 0;
    const snapshots = () => told("on", (saved = Math.floor(clock / 5000) * 5000));
    const go = (seconds: number, now: () => Facts) => run(d, seconds, now, () => { clock += FRAME * 1000; });
    go(4 + random() * 40, snapshots);
    if (d.phase === "saving") turning++;
    d.update(told("off", saved), FRAME);
    const { index } = d.saved, cube = copy(d.saved.cube); // what the water holds while it is dead
    assert.equal(index, formation(saved));
    for (let again = random() < 0.4 ? 3 : 1; again > 0; again--) { // sometimes the power goes again on the way back
      go(random() * 6, () => told("off", saved));
      assert.ok(!d.power);
      if (again > 1) go(random() * 2.5, () => told("on", saved));
    }
    for (let t = 0; t < 6 && (t === 0 || d.phase === "waking"); t += FRAME) d.update(told("on", saved), FRAME);
    assert.equal(d.phase, "running");
    assert.equal(d.saved.index, index);
    assert.ok(same(d.cube, cube) && looks(d.cube, shape(index)), `round ${round}`);
    run(d, 4, () => told("on", clock + 60_000));
    assert.ok(same(d.cube, cube), "it stays like that long enough to see it");
  }
  assert.ok(turning > 20, "some of these cuts came while it was still turning");
});

test("without power it keeps trying to turn, and never gets anywhere", () => {
  const d = new Director();
  run(d, 8, () => told("on", T));
  run(d, 5, () => told("off", T));
  assert.equal(d.phase, "dead");
  const cube = copy(d.cube);
  let tries = 0, furthest = 0, before = 0, still = 0, yaw = 0, moved = 0;
  for (let t = 0; t < 60; t += FRAME) {
    const { turn, look, at } = d.update(told("off", T), FRAME), angle = Math.max(...turn.slice(1).map(Math.abs));
    furthest = Math.max(furthest, angle);
    if (before > 0.3 && angle < 0.12) { tries++; before = 0; } else before = Math.max(before, angle);
    still = angle < 0.01 ? still + FRAME : 0;
    assert.ok(still < 1.5, "it never gives up for long");
    assert.equal(look.red, look.red); // a number, whatever the fault does
    moved += Math.abs(at.yaw - yaw); yaw = at.yaw;
  }
  assert.ok(tries > 20, `${tries} tries in a minute`);
  assert.ok(furthest > 0.5 && furthest < Math.PI / 2 - 0.2, "a try never becomes a real turn");
  assert.ok(moved > 3, "and it goes on turning in the air");
  assert.ok(same(d.cube, cube), "what it holds hasn't changed");
});

test("without power it lies in the water: whatever it tries, its lowest corner never comes out", () => {
  let highest = -9, deepest = 9;
  for (let round = 0; round < 10; round++) {
    const d = new Director();
    run(d, 6 + round * 1.7, (t) => told("on", T + t * 1000)); // the way it hangs is different every time
    run(d, 2.5, () => told("off", T));
    for (let t = 0; t < 25; t += FRAME) {
      const { cube, pose, at, look } = d.update(told("off", T), FRAME);
      const corners = cube.flatMap((m, i) => [-1, 1].flatMap((x) => [-1, 1].flatMap((y) => [-1, 1].map((z) => {
        const [a, b, c] = HOMES[i]!, away = 1 + look.gap;
        return apply(pose, apply(m, [a * away + x * 0.46, b * away + y * 0.46, c * away + z * 0.46]))[1]!;
      }))));
      const low = HOVER + at.y + Math.min(...corners);
      highest = Math.max(highest, low); deepest = Math.min(deepest, low);
    }
  }
  assert.ok(highest < -0.05, `it came up to ${highest.toFixed(2)}`);
  assert.ok(deepest > -1.3, `it went down to ${deepest.toFixed(2)}`); // and it doesn't drown
});

test("a machine that goes on without its old memory doesn't get its old formation back", () => {
  const d = new Director(), old = T, fresh = T + 5 * SAVE_EVERY * 1000;
  run(d, 6, () => told("on", old));
  run(d, 5, () => told("off", old));
  d.update(told("on", fresh, false), FRAME);
  run(d, 4, () => told("on", fresh, false));
  assert.equal(d.saved.index, formation(fresh));
  assert.ok(looks(d.cube, shape(formation(fresh))));
  assert.ok(same(d.cube, d.saved.cube));
});

test("nobody knows how things are: the cube waits, it doesn't die and doesn't change", () => {
  const d = new Director();
  run(d, 6, () => told("on", T));
  run(d, 60, (t) => told("unsure", T + t * 1000));
  assert.ok(d.power);
  assert.equal(d.saved.index, formation(T));
});

/** What a cube with less motion does, frame by frame. */
const calmly = (d: Director, seconds: number, power: Facts["power"], saved = T) => Array.from({ length: Math.round(seconds / FRAME) }, () => {
  const f = d.update(told(power, saved), FRAME, true);
  return { y: f.at.y, yaw: f.at.yaw, x: f.at.x, red: f.look.red, sink: f.look.sink, surge: f.look.surge, glitch: f.look.glitch, turning: f.turn.slice(1).map(Math.abs).join() };
});
const reach = (list: number[]) => Math.max(...list) - Math.min(...list);

test("with less motion the cube snaps to every new formation", () => {
  const d = new Director();
  calmly(d, FRAME, "on");
  assert.ok(looks(d.cube, shape(formation(T))));
  calmly(d, 20, "on");
  const [first] = calmly(d, FRAME, "on", T + SAVE_EVERY * 1000);
  assert.ok(looks(d.cube, shape(formation(T + SAVE_EVERY * 1000))) && same(d.cube, d.saved.cube));
  assert.equal(first!.turning, "0,0,0");
});

test("with less motion the cube floats up and down, and does nothing else", () => {
  const d = new Director(), seen = calmly(d, 20, "on");
  assert.ok(reach(seen.map((s) => s.y)) > 0.4, "it floats");
  assert.ok(reach(seen.map((s) => s.yaw)) < 0.01 && reach(seen.map((s) => s.x)) < 0.01, "it doesn't turn or drift");
  assert.ok(seen.every((s, i) => !i || Math.abs(s.y - seen[i - 1]!.y) < 0.3 * FRAME), "it never hurries");
});

test("with less motion a power cut is a quiet one", () => {
  const d = new Director();
  calmly(d, 5, "on");
  const before = copy(d.cube), dead = calmly(d, 10, "off"), end = dead.at(-1)!;
  assert.equal(d.phase, "dead");
  assert.ok(end.red > 0.99 && end.sink > 0.99, "it goes red and lies in the water");
  assert.ok(!looks(d.cube, before));
  assert.ok(dead[1]!.sink < 0.1, "it sinks, it isn't just there");
  assert.ok(dead.every((s) => !s.surge && !s.glitch && s.turning === dead[0]!.turning), "it doesn't struggle or shake");
  const back = calmly(d, FRAME, "on");
  assert.ok(same(d.cube, d.saved.cube) && looks(d.cube, before), "it is at once what it was");
  assert.ok(back[0]!.sink > 0.9 && calmly(d, 10, "on").at(-1)!.sink < 0.01, "and then it rises");
});

test("less motion can be switched on and off at any moment", () => {
  const d = new Director();
  let last = d.update(told("on", T), FRAME).at;
  for (let t = 0; t < 60; t += FRAME) {
    const { at } = d.update(told("on", T), FRAME, Math.floor(t / 3) % 2 === 0);
    for (const key of ["x", "y", "z", "yaw", "pitch", "roll"] as const) assert.ok(Math.abs(at[key] - last[key]) < 0.03, `${key} jumps after ${t.toFixed(1)} s`);
    last = { ...at };
  }
});

test("the page opens on a dead server without acting out its death", () => {
  const d = new Director();
  const { look } = d.update(told("off", T), FRAME);
  assert.equal(d.phase, "dead");
  assert.equal(look.red, 1);
  assert.equal(d.saved.index, formation(T));
});

test("the recorded power cut: it dies with the server and comes back as it was", () => {
  const film = recording(), d = new Director(0, true), seen: [string, number, number][] = [];
  let shown = "";
  run(d, film.length, (t) => facts({ live: film.live(t), now: film.now(t), ages: film.ages, down: false }), (t) => { if (d.phase !== shown) seen.push([(shown = d.phase), t, d.saved.index]); });
  const at = (phase: string) => seen.find(([p]) => p === phase)!;
  assert.ok(Math.abs(at("dying")[1] - 3) < 0.1, "it dies when the power goes, not when virtax notices");
  assert.ok(at("waking")[1] > film.marks.at(-1)! - 0.1, "it comes back when the machines answer, not before");
  const back = seen.findIndex(([p]) => p === "waking") + 1;
  assert.equal(seen[back]![0], "running");
  assert.equal(seen[back]![2], at("dying")[2]);
});

test("a replay shows the whole formation before the power goes, so that you recognise it when it comes back", () => {
  // The live page opens with a turn that takes longer than a replay leaves before the cut.
  const again = script([recovery(["suspected", "fencing", "choosing", "restoring", "rerouting", "done"], { result: "done" })], { readyAt: new Map([["pnt_1", T - 2000]]) });
  for (const film of [recording(), again]) {
    const d = new Director(0, true), now = (t: number) => facts({ live: film.live(t), now: film.now(t), ages: film.ages, down: false }), before = formation(now(0).saved);
    let whole = 0, back = false;
    run(d, film.length, now, () => {
      if (d.power && !back) { assert.equal(d.saved.index, before); assert.ok(looks(d.cube, shape(before))); whole += FRAME; }
      back ||= !d.power;
    });
    assert.ok(back && whole > 2.4, `whole for ${whole.toFixed(1)} s before the cut`);
  }
});

test("what the cube is told, case by case", () => {
  const dead = [worker("worker-0", { health: "dead", power: "unknown" }), worker("worker-1")];
  const is = (l: Live, power: Facts["power"], text: string, name = "shop") => { const f = read(l); assert.deepEqual([f.power, f.top?.name, f.top?.text], [power, name, text]); return f; };

  is(live([machine()], two), "on", "Running on worker-0");
  is(live([machine()], dead), "off", "Down with worker-0");
  is(live([machine({ state: "recovering" })], dead, [recovery(["suspected", "fencing"], { to: null })]), "off", "Down with worker-0");
  is(live([machine({ state: "recovering" })], dead, [recovery(["suspected", "fencing", "choosing", "retiring", "restoring"])]), "off", "Starting on worker-1");
  is(live([machine({ worker: "worker-1" })], dead, [recovery(["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting", "done"], { result: "done" })]), "on", "Running on worker-1");
  is(live([machine({ state: "failed" })], dead, [recovery(["suspected", "fencing"], { result: "failed", to: null })]), "off", "Not restored");
  is(live([machine()], two, [recovery(["suspected"], { result: "failed", to: null, may_retry: true, called_off: true })]), "on", "Running on worker-0");
  is(live([machine({ state: "recovering" })], two, [recovery(["fencing"], { to: null })]), "unsure", "Being restored by hand");
  is(live([machine()], [worker("worker-0", { last_heard_at: T - 6500 }), worker("worker-1")]), "unsure", "No answer from worker-0 for 6 s");
  is(live([machine()], two, [], { link: "lost" }), "unsure", "Not known");

  const restarted = recovery(["suspected"], { result: "failed", to: null, restarted: true });
  assert.equal(is(live([machine({ state: "failed" })], two, [restarted]), "off", "Restarted, memory lost").whole, false);
  assert.equal(is(live([machine()], two, [{ ...restarted, may_retry: true }]), "on", "Running on worker-0").whole, false);

  // A machine that is on no server: being moved, not started anywhere, stopped by someone, or gone without a record.
  const gone = machine({ worker: null, state: "recovering" });
  is(live([gone], dead, [recovery(["suspected", "fencing", "choosing"])]), "off", "Down with worker-0");
  is(live([gone], dead, [recovery(["suspected", "fencing", "choosing", "retiring", "restoring"])]), "off", "Starting on worker-1");
  is(live([gone], [dead[0]!, worker("worker-1", { health: "dead" })], [recovery(["suspected", "fencing", "choosing", "retiring", "restoring"])]), "off", "Waiting for a server");
  is(live([{ ...gone, state: "failed" }], dead, [recovery(["suspected", "fencing", "choosing", "retiring", "restoring"], { result: "failed" })]), "off", "Not restored");
  is(live([gone], two), "off", "Down");
  is(live([{ ...gone, state: "protected" }], two), "off", "Down");
  const stopped = machine({ worker: null, state: "unprotected" });
  is(live([stopped], two), "on", "Not running");
  is(live([stopped, machine({ name: "mail", worker: "worker-1" })], two), "on", "Running on worker-1", "mail");
  is(live([stopped], dead, [recovery(["suspected", "done"], { result: "done", to: "worker-0" })]), "on", "Not running");

  const bare = is(live([machine({ state: "unprotected", last_ready_at: null })], two), "on", "Not protected");
  assert.equal(bare.saved, null);
  assert.equal(bare.low, null);
  assert.deepEqual(read(live([], [], [], { status: null, link: "connecting" })), { known: false, power: "unsure", saved: null, whole: true, top: null, low: null });

  // It lies in the water as soon as the power is gone. Two machines with one name may both run, so those aren't down.
  const cut = [worker("worker-0", { power: "off", last_heard_at: T - 2500 }), worker("worker-1")];
  is(live([machine(), machine({ name: "mail", worker: "worker-1" })], cut), "off", "Down with worker-0");
  is(live([machine()], [worker("worker-0", { power: "off" }), worker("worker-1")]), "on", "Running on worker-0");
  is(live([], cut), "off", "Dead", "worker-0 and worker-1");
  is(live([{ ...stopped, warning: "2 protected machines have this name" }], two), "on", "Not protected");
});

test("with several machines the cube is about those that are down, and as old as the oldest copy", () => {
  const all = [machine(), machine({ name: "mail", last_ready_at: T - 4000 }), machine({ name: "ledger", worker: "worker-1", last_ready_at: T - 7000 })];
  const fine = read(live(all, two));
  assert.deepEqual([fine.power, fine.top?.name, fine.saved, fine.low?.text], ["on", "3 machines", T - 7000, "Snapshot 7 s old"]);
  const hand = read(live(all, two, [recovery(["fencing"], { machine: "mail", to: null })]));
  assert.deepEqual([hand.power, hand.top?.name], ["unsure", "mail"]);
  const quiet = read(live(all, [worker("worker-0"), worker("worker-1", { last_heard_at: T - 5000 })]));
  assert.deepEqual([quiet.power, quiet.top?.name, quiet.top?.text], ["unsure", "ledger", "No answer from worker-1 for 5 s"]);
  const down = read(live(all, [worker("worker-0", { health: "dead" }), worker("worker-1")]));
  assert.deepEqual([down.power, down.top?.name, down.saved, down.low?.text], ["off", "shop and mail", T - 4000, "Snapshot 4 s old"]);
});
