import assert from "node:assert/strict";
import { test } from "node:test";
import { next } from "../src/away.ts";

/** Where the menu is after the page was at each of these places, one after the other. */
const after = (...places: number[]) => places.reduce((now, y) => next(now.away, now.from, y), { away: false, from: 0 }).away;

test("the menu leaves when somebody scrolls down, and comes back when they scroll up", () => {
  assert.equal(after(40), true);
  assert.equal(after(40, 90, 150), true);
  assert.equal(after(40, 90, 150, 130), false);
});

test("at the top of the page the menu is always there", () => {
  assert.equal(after(40, 90, 10), false);
  assert.equal(after(0), false);
});

test("a finger that only rests on the page doesn't move the menu", () => {
  assert.equal(after(40, 90, 87, 91, 88), true);
  assert.equal(after(40, 90, 80, 83, 79), false);
});

test("slow scrolling adds up", () => {
  assert.equal(after(30, 90, 80, 82, 84, 87), true); // back at 80, then away again
  assert.equal(after(30, 90, 88, 86, 83), false);
});

test("when the page jumps by itself, the menu stays as it was", () => {
  assert.equal(after(40, 180, 360, 540, 300), true); // turning a page of the list goes up to its start
  assert.equal(after(40, 180, 170, 600), false);
});
