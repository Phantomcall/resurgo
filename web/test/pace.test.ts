import assert from "node:assert/strict";
import { test } from "node:test";
import { Pace } from "../src/scene/pace.ts";

/** Runs a pretend computer for a while. `cost` gives the milliseconds a frame takes for that many pixels. */
function run(cost: (pixels: number) => number, screen = 2_304_000, frames = 1200) {
  const pace = new Pace();
  let changes = 0;
  for (let i = 0; i < frames; i++) {
    const drawn = Math.min(pace.pixels, screen);
    if (pace.frame(cost(drawn), drawn)) changes++;
  }
  return { pixels: Math.min(pace.pixels, screen), changes };
}

test("a fast computer keeps every pixel", () => {
  assert.deepEqual(run(() => 16.7), { pixels: 2_304_000, changes: 0 });
});
test("a slow one gets fewer, until it is smooth", () => {
  const { pixels } = run((p) => Math.max(16.7, p / 60_000));
  assert.ok(pixels < 1_300_000 && pixels >= 700_000, String(pixels));
});
test("a power-saving laptop that always shows 30 frames a second keeps its sharp picture", () => {
  assert.deepEqual(run(() => 33.3), { pixels: 2_304_000, changes: 2 });
});
test("a hidden tab doesn't count as slow", () => {
  assert.deepEqual(run(() => 1000), { pixels: 2_304_000, changes: 0 });
});
