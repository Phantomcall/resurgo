import assert from "node:assert/strict";
import { afterEach, beforeEach, test } from "node:test";
import { fakeApi } from "../dev/api.ts";
import { type Connection, type Live, connect } from "../src/live/connection.ts";
import { silentFor } from "../src/live/view.ts";

const shop = {
  name: "shop", worker: "worker-0", state: "protected", last_ready_point: "pnt_1",
  last_ready_at: "2026-12-26T10:00:05.120Z", strict: false, warning: null,
};
const good = { machines: [shop], workers: [{ name: "worker-0", health: "alive", power: "on" }] };

let api: ReturnType<typeof fakeApi>;
let url: string;
let connection: Connection;

beforeEach(async () => {
  api = fakeApi();
  api.status({ body: good });
  url = await api.start();
  connection = connect(url);
});
afterEach(async () => {
  connection.close();
  await api.stop();
});

/** Waits for the screen's state to match, and says how long it took. */
function until(wanted: (live: Live) => boolean, within = 5000): Promise<number> {
  const started = Date.now();
  return new Promise((resolve, reject) => {
    const look = () => {
      if (!wanted(connection.get())) return;
      clearTimeout(timer);
      stop();
      resolve(Date.now() - started);
    };
    const stop = connection.subscribe(look);
    const timer = setTimeout(() => (stop(), reject(new Error(`Not seen. State: ${JSON.stringify(connection.get())}`))), within);
    look();
  });
}

test("shows what the API says", async () => {
  await until((l) => l.link === "live");
  const { status, problem, clockAhead } = connection.get();
  assert.equal(status?.machines[0]?.last_ready_at, Date.parse("2026-12-26T10:00:05.120Z"));
  assert.equal(problem, null);
  assert.equal(clockAhead, 0);
});

test("remembers when a snapshot was ready after a newer one takes its place", async () => {
  await until((l) => l.link === "live");
  api.status({ body: { ...good, machines: [{ ...shop, last_ready_point: "pnt_2", last_ready_at: "2026-12-26T10:00:10Z" }] } });
  await until((l) => l.status?.machines[0]?.last_ready_point === "pnt_2");
  assert.deepEqual([...connection.get().readyAt!], [["pnt_1", Date.parse("2026-12-26T10:00:05.120Z")], ["pnt_2", Date.parse("2026-12-26T10:00:10Z")]]);
});

test("an event updates the screen at once", async () => {
  await until((l) => l.link === "live" && api.streams() === 1);
  await until(() => api.streams() === 1);
  api.status({ body: { ...good, machines: [{ ...shop, state: "recovering" }] } });
  api.send({ at: "2026-12-26T10:00:06Z", kind: "recovery_step", machine: "shop" });
  const took = await until((l) => l.status?.machines[0]?.state === "recovering");
  assert.ok(took < 500, `took ${took} ms`);
});

test("without any event, a change still shows within 2 seconds", async () => {
  await until((l) => l.link === "live");
  api.status({ body: { ...good, machines: [{ ...shop, state: "failed" }] } });
  const took = await until((l) => l.status?.machines[0]?.state === "failed");
  assert.ok(took < 2000, `took ${took} ms`);
});

test("alerts are kept, newest first, whether or not events are named", async () => {
  await until((l) => l.link === "live" && api.streams() === 1);
  api.send({ at: "2026-12-26T10:00:06Z", kind: "alert", detail: "first" });
  api.send({ at: "2026-12-26T10:00:07Z", kind: "alert", detail: "second" }, "alert");
  await until((l) => l.alerts.length === 2);
  assert.deepEqual(connection.get().alerts.map((a) => a.detail), ["second", "first"]);
});

test("a stopped API is noticed, the last news is kept, and it recovers by itself", async () => {
  await until((l) => l.link === "live");
  const port = Number(new URL(url).port);
  await api.stop();
  const took = await until((l) => l.link === "lost", 9000);
  assert.ok(took >= 5000 && took < 7500, `took ${took} ms`);
  assert.match(connection.get().problem ?? "", /Can’t reach the status API/);
  assert.equal(connection.get().status?.machines[0]?.name, "shop");

  api = fakeApi();
  api.status({ body: good });
  await api.start(port);
  await until((l) => l.link === "live" && l.problem === null);
  await until(() => api.streams() === 1, 6000).catch(() => assert.fail("the event stream did not come back"));
});

test("a connection that stalls for a few seconds is no outage", async () => {
  await until((l) => l.link === "live");
  api.status({ hang: true });
  await until((l) => l.problem !== null);
  await new Promise((done) => setTimeout(done, 1500)); // more than 3 seconds without news by now
  assert.equal(connection.get().link, "live");
  api.status({ body: good });
  await until((l) => l.problem === null);
  assert.equal(connection.get().link, "live");
});

test("an API that hangs counts as lost", async () => {
  await until((l) => l.link === "live");
  api.status({ hang: true });
  await until((l) => l.link === "lost" && l.problem !== null, 9000);
  assert.match(connection.get().problem ?? "", /too long/);
});

test("a wrong answer is named, never shown", async () => {
  await until((l) => l.link === "live");
  api.status({ body: { ...good, machines: [{ ...shop, state: "sleeping" }] } });
  await until((l) => l.problem !== null);
  assert.match(connection.get().problem ?? "", /machines\[0\]\.state should be one of protected, .* but it is "sleeping"/);
  assert.equal(connection.get().status?.machines[0]?.state, "protected");
  assert.equal(connection.get().unreadable, true);
  api.status({ code: 500, body: null });
  await until((l) => l.problem?.includes("error 500") ?? false);
  assert.equal(connection.get().unreadable, false);
  api.status({ raw: "<html>" });
  await until((l) => l.problem?.includes("isn’t JSON") ?? false);
});

test("an API without news says why, in its own words", async () => {
  await until((l) => l.link === "live");
  const none = (raw: string) => ({ code: 503, raw, headers: { "content-type": "text/plain; charset=utf-8" } });
  api.status(none("no fresh answer for 4 s: cannot reach virtax at 10.77.0.10"));
  await until((l) => l.told === "cannot reach virtax at 10.77.0.10");
  assert.equal(connection.get().problem, "The status API has no news: cannot reach virtax at 10.77.0.10");
  assert.equal(connection.get().link, "live", "one answer without news is no outage");
  await until((l) => l.link === "lost", 9000);
  assert.equal(connection.get().told, "cannot reach virtax at 10.77.0.10");
  assert.equal(connection.get().status?.machines[0]?.name, "shop");

  // Only a reason in plain text is the API's own. This is a web server or a proxy in between.
  for (const [body, type] of [["<html>Service Unavailable</html>", "text/html"], ["  ", "text/plain"]] as const) {
    api.status({ ...none(body), headers: { "content-type": type } });
    await until((l) => l.problem === "The status API answered with error 503.");
    assert.equal(connection.get().told, null);
    api.status(none("again"));
    await until((l) => l.told === "again");
  }
  api.status({ body: good });
  await until((l) => l.link === "live" && l.told === null && l.problem === null);
});

test("a cluster whose clock is far off still gives true ages", async () => {
  api.status({ body: good, headers: { date: new Date(Date.now() + 60_000).toUTCString() } });
  await until((l) => l.clockAhead !== 0);
  assert.ok(Math.abs(connection.get().clockAhead - 60_000) < 1000);
});

test("a viewer's clock that is a little fast doesn't make a server look silent", async () => {
  const theirs = Date.now() - 1500, workers = [{ ...good.workers[0]!, last_heard_at: new Date(theirs - 3200).toISOString() }];
  api.status({ body: { ...good, workers }, headers: { date: new Date(theirs).toUTCString() } });
  await until((l) => l.status?.workers[0]?.last_heard_at != null);
  const live = connection.get();
  assert.ok(live.heardAt! - live.status!.workers[0]!.last_heard_at! > 4000, "by this clock it would be");
  assert.equal(silentFor(live.status!.workers[0]!, live), null);
});
