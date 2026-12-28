import assert from "node:assert/strict";
import { test } from "node:test";

// The routes read the address as soon as they load, and only a browser has one.
Object.assign(globalThis, { location: { hash: "" } });
const { parse } = await import("../src/route.ts");

test("online, every address without a page there opens the recording", () => {
  for (const hash of ["", "#/", "#/overview", "#/recoveries", "#/recoveries/rec_1", "#/recording", "#/nonsense"]) {
    assert.deepEqual(parse(hash, true), { page: "recording", id: null }, hash);
  }
  assert.deepEqual(parse("#/evidence", true), { page: "evidence", id: null });
  assert.deepEqual(parse("#/evidence/r-0012", true), { page: "evidence", id: "r-0012" });
});

test("next to a cluster, the pages stay as they are", () => {
  assert.deepEqual(parse(""), { page: "overview", id: null });
  assert.deepEqual(parse("#/recoveries/rec_1"), { page: "recoveries", id: "rec_1" });
});
