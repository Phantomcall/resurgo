import assert from "node:assert/strict";
import { test } from "node:test";
import { facts } from "../src/cube/follow.ts";
import type { Recovery } from "../src/live/contract.ts";
import { recording, script, together } from "../src/replay.ts";
import { tell } from "../src/words.ts";
import { two } from "./two.ts";

test("a replay shows every step long enough to read, in order, with the real clock", () => {
  const film = script(two);
  const gaps = film.marks.slice(1).map((m, i) => m - film.marks[i]!);
  assert.ok(gaps.every((g) => g === 0 || g >= 1.09), gaps.join());
  assert.ok(gaps.every((g) => g <= 2.7));
  two[0]!.steps.forEach((s, i) => assert.ok(Math.abs(film.now(film.marks[i]!) - s.at) < 1));
  assert.equal(film.live(0).recoveries.length, 0);
  assert.deepEqual(film.live(film.length).recoveries.map((r) => r.result), ["done", "done"]);
});

test("a replay shows the snapshot that was restored, if this page saw it", () => {
  const [r] = two as [Recovery], at = r.steps[0]!.at - 40_000;
  const film = script([r], { readyAt: new Map([[r.point!, at]]) });
  for (const t of [0, film.length / 2, film.length]) assert.equal(facts({ live: film.live(t), now: film.now(t), ages: film.ages, down: false }).saved, at);
  assert.equal(film.ages, false, "the snapshots after it are still not known");
});

test("a replay of a failure stops where it stopped", () => {
  const failed: Recovery = { ...two[0]!, to: null, result: "failed", steps: two[0]!.steps.slice(0, 2) };
  const film = script([failed], { workers: ["worker-1"] });
  const end = film.live(film.length);
  assert.equal(end.status!.machines[0]!.state, "failed");
  assert.deepEqual(end.status!.workers.map((w) => [w.name, w.health, w.power]), [["worker-0", "dead", "unknown"], ["worker-1", "alive", "on"]]);
});

test("a replay of a server that came back ends with everything where it was", () => {
  const off: Recovery = { ...two[0]!, to: null, result: "failed", may_retry: true, reason: "worker-0 is alive again, so its power was not cut and nothing was restored", steps: two[0]!.steps.slice(0, 2) };
  const film = script(together([off], off.id), { workers: ["worker-1"] });
  assert.equal(film.live(film.marks[1]! + 0.1).status!.workers[0]!.health, "dead");
  const end = film.live(film.length).status!;
  assert.deepEqual([end.machines[0]!.state, end.machines[0]!.worker, end.workers[0]!.health, end.workers[0]!.power], ["protected", "worker-0", "alive", "on"]);
  assert.equal(tell(film.live(film.length), film.now(film.length), film.now(film.length), film.ages).head, "worker-0 is alive again.", "nobody knows when its snapshots were taken, so none is called late");
  assert.deepEqual(together([{ ...off, refused: true }], off.id), []);
  // The machine's next snapshot shows that the server had restarted. That is no part of the replay, and has none of its own.
  const lost: Recovery = { ...off, id: "lost", may_retry: false, restarted: true, steps: [{ step: "suspected", at: off.steps[0]!.at + 9000 }] };
  assert.deepEqual([together([lost, off], off.id).map((r) => r.id), together([lost, off], "lost")], [[off.id], []]);
});

test("a machine that went back to its own server is there at the end of the replay, and that server runs again", () => {
  const home: Recovery = { ...two[0]!, to: "worker-0" }, film = script(together([home], home.id), { workers: ["worker-0", "worker-1"] });
  const said = (t: number) => tell(film.live(t), film.now(t), film.now(t), film.ages);
  // The record keeps only the last choice. When Lifeline made it, and what the other server did, isn't known.
  assert.match(said(film.marks[4]! + 0.1).detail, /worker-0 is off for certain, .* can start on a healthy server/);
  const end = film.live(film.length).status!;
  assert.deepEqual(end.workers.map((w) => [w.name, w.health, w.power]), [["worker-0", "alive", "on"]]);
  assert.deepEqual([end.machines[0]!.worker, end.machines[0]!.state], ["worker-0", "protected"]);
  assert.equal(said(film.length).head, "shop-0 is back, with its memory.");
  assert.equal(facts({ live: film.live(film.length), now: film.now(film.length), ages: false, down: false }).power, "on");
});

test("machines that lost the same server are replayed together", () => {
  const [first, second] = two as [Recovery, Recovery];
  const later = { ...first, id: "later", steps: first.steps.map((s) => ({ ...s, at: s.at + 3_600_000 })) };
  const asked = { ...first, id: "asked", steps: first.steps.slice(1) };
  assert.deepEqual(together([later, second, asked, first], "rec_0001").map((r) => r.id), ["rec_0001", "rec_0002"]);
  assert.deepEqual(together([later, second, asked, first], "asked").map((r) => r.id), ["asked"]);
  assert.deepEqual(together(two, "missing"), []);
});

test("the recorded power cut is told in the words of the live page, and ends with nothing lost", () => {
  const film = recording(), said = (t: number) => tell(film.live(t), film.now(t), film.now(t), film.ages);
  assert.notEqual(said(2.9).head, "worker-0 has lost its power.");
  for (const t of [3.05, 5.9]) {
    assert.equal(said(t).head, "worker-0 has lost its power.");
    assert.equal(said(t).detail, "virtax hasn’t noticed, so it still calls the server running. The newest snapshot of shop is already in the pool.");
  }
  assert.notEqual(said(6.1).head, "worker-0 has lost its power.");
  const end = said(film.length);
  assert.equal(end.head, "shop is back, with its memory.");
  assert.match(end.detail, /^It answered on worker-1 1\.4 seconds after worker-0 was found dead\. .*191/);
});

test("the recorded power cut shows the snapshots that were really there", () => {
  const film = recording(), saved = (t: number) => (film.now(t) - film.live(t).status!.machines[0]!.last_ready_at!) / 1000;
  const oldest = Math.max(...Array.from({ length: 200 }, (_, i) => saved((i / 200) * film.length)));
  assert.ok(oldest > 5 && oldest < 7, `${oldest}`);
});

test("a replayed restore by hand keeps both servers running", () => {
  const asked: Recovery = { ...two[0]!, steps: two[0]!.steps.slice(1) };
  const film = script([asked]), seen = new Set<string>();
  for (let t = 0; t < film.length; t += 1 / 30) {
    const now = film.live(t);
    assert.ok(now.status!.workers.every((w) => w.health === "alive"));
    seen.add(facts({ live: now, now: film.now(t), ages: false, down: false }).power);
  }
  assert.deepEqual([...seen], ["on", "unsure"], "nobody cut any power, so the cube never goes dark");
  assert.equal(film.live(film.length).status!.machines[0]!.worker, "worker-1");
});
