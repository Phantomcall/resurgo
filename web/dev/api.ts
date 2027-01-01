/**
 * A stand-in for Jason's status API, for building the control room before the real one exists.
 *
 *   npm run api            a power cut at its real speed, with Lifeline's times of 30 December (run r-20261230-152009, in strict mode), every 40 seconds
 *   npm run api -- two     a slower one with two machines, from 26 December (run cut-085751), when only virtax said that a server is dead
 *   npm run api -- stuck   the power-off can't be confirmed, so nothing is restored
 *   npm run api -- broken  the machine doesn't start from its snapshot, so it is on no server until someone acts
 *   npm run api -- back    the server is alive again before its power is cut, so nothing is moved
 *   npm run api -- restart the server restarts before virtax notices, so its machine loses its memory
 *   npm run api -- both    the other server dies too, and someone switches the first one on again (run r-20261229-110829)
 *   npm run api -- hand    nothing breaks: someone runs `resurgo restore`, the first time with a typo
 *   npm run api -- stopped someone stops a protected machine, and starts it again 20 seconds later
 *   npm run api -- twins   two protected machines have the same name, so Lifeline protects neither
 *   npm run api -- blind   Resurgo loses sight of virtax, so the API only says why it has no news
 *   npm run api -- calm    nothing goes wrong
 *   npm run api -- empty   nothing is protected yet
 *   npm run api -- many    four servers and ten machines
 */
import { createServer, type ServerResponse } from "node:http";
import type { AddressInfo } from "node:net";

export type Answer = { code?: number; body?: unknown; raw?: string; headers?: Record<string, string>; hang?: boolean };

export function fakeApi() {
  let status: Answer = { body: { machines: [], workers: [] } };
  let recoveries: Answer = { body: [] };
  const streams = new Set<ServerResponse>();
  const server = createServer((request, response) => {
    if (request.url === "/v1/events") {
      response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-store" }).write(": hello\n\n");
      streams.add(response);
      response.on("close", () => streams.delete(response));
      return;
    }
    const answer = { "/v1/status": status, "/v1/recoveries": recoveries }[request.url ?? ""] ?? { code: 404, body: null };
    if (answer.hang) return;
    response.writeHead(answer.code ?? 200, { "content-type": "application/json", ...answer.headers });
    response.end(answer.raw ?? JSON.stringify(answer.body));
  });
  return {
    status: (next: Answer) => void (status = next),
    recoveries: (next: Answer) => void (recoveries = next),
    send(event: Record<string, unknown>, name?: string) {
      for (const stream of streams) stream.write(`${name ? `event: ${name}\n` : ""}data: ${JSON.stringify(event)}\n\n`);
    },
    streams: () => streams.size,
    start: (port = 0) =>
      new Promise<string>((resolve) => server.listen(port, "127.0.0.1", () => resolve(`http://127.0.0.1:${(server.address() as AddressInfo).port}`))),
    stop: () =>
      new Promise<void>((resolve) => {
        server.close(() => resolve());
        server.closeAllConnections();
      }),
  };
}

const NAMES = ["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting", "done"];
/** Seconds after the power cut at which each step began, as Lifeline saved them. */
const CUT = [[0.42, 0.42, 0.46, 0.46, 0.49, 0.71, 1.81]];
/** The same from before Lifeline watched the servers itself. One row per machine. The scenes in which something goes wrong use these too, to leave time to look. */
const SLOW = [
  [7.7, 10.2, 10.26, 10.3, 10.32, 11.27, 13.33],
  [7.7, 10.2, 10.35, 10.36, 10.39, 11.47, 13.38],
];
/** Seconds after `resurgo restore`, from run byhand-091917. No server died, so there is no first step. */
const HAND = [[NaN, 0, 17.25, 17.25, 17.27, 17.59, 18.34]];
/**
 * Quorum's run r-20261229-110829: the server that is getting the machine loses its power too. Someone switches the first
 * one on again, and Lifeline takes that one as soon as it is sure that the other is off.
 */
const BOTH = [[7.51, 10.01, 10.05, 10.05, 10.07, 53.03, 53.89]];
const TOO = { cut: 10.2, dead: 20.5, on: 15.2, answers: 33, alive: 35.5, chosen: 52.4 };
/** Lifeline really tries for 30 seconds. This is shorter, to have it on the screen sooner. */
const GIVES_UP = 14;
/** In the scene "back": seconds after the power cut at which the server is alive again. */
const RETURNS = 12.5;
/** In the scene "restart": when the server answers again, and when Lifeline sees that the machine has restarted. Really 30 seconds. */
const BOOTED = 10, NOTICED = 13;
/** When virtax calls the server dead, after a power cut on 1 January. In the scene "cut", shop is back long before that. */
const VIRTAX = 7.2;
const CALM = 6;
const SCENES = ["cut", "two", "stuck", "broken", "back", "restart", "both", "hand", "stopped", "twins", "blind", "calm", "empty", "many"] as const;
type Scene = (typeof SCENES)[number];
type Recovery = { id: string; machine: string; from: string; to: string | null; point: string | null; result: string; reason: string | null; may_retry: boolean; refused: boolean; called_off: boolean; restarted: boolean; heard?: { writes: number; differed: number }; steps: { step: string; at: string }[] };

async function replay(scene: Scene) {
  const AGAIN = scene === "both" ? 80 : 40;
  const api = fakeApi();
  const iso = (ms: number) => new Date(ms).toISOString();
  const began = Date.now();
  const past: Recovery[] = [];
  const told = new Set<string>();
  const machine = (name: string, worker: string | null, at: number | null, change = {}) =>
    ({ name, worker, state: at === null ? "unprotected" : "protected", last_ready_point: at === null ? null : `pnt_${at}`, last_ready_at: at === null ? null : iso(at), strict: false, warning: null, ...change });
  /** A snapshot every five seconds, ready a little later. Nothing new after `until`. */
  const every = (from: number, now: number, until = now) => from + Math.floor((Math.min(now, until) - from) / 5000) * 5000;

  const tick = () => {
    const now = Date.now();
    const round = Math.floor((now - began) / 1000 / AGAIN);
    const cut = began + (round * AGAIN + CALM) * 1000;
    const breaks = scene === "cut" || scene === "two" || scene === "stuck" || scene === "broken" || scene === "back" || scene === "restart" || scene === "both" || scene === "hand";
    const since = (after: number) => now >= cut + after * 1000;
    if (scene === "blind" && now >= cut && now < cut + 20_000) {
      const none = { code: 503, raw: `no fresh answer for ${2 + Math.floor((now - cut) / 1000)} s: cannot reach virtax at 10.77.0.10`, headers: { "content-type": "text/plain; charset=utf-8" } };
      api.status(none);
      api.recoveries(none);
      return;
    }
    const victims = scene === "two" ? ["mail", "shop"] : ["shop"];

    const restart: Recovery = {
      id: `rec_${cut}`, machine: "shop", from: "worker-0", to: null, point: `pnt_${every(cut - 7000, now, cut)}`, result: "failed",
      reason: `shop started again on worker-0 without its memory. Its last good snapshot, pnt_${every(cut - 7000, now, cut)}, is kept, and no new ones are taken`,
      may_retry: false, refused: false, called_off: false, restarted: true, steps: [{ step: "suspected", at: iso(cut + NOTICED * 1000) }],
    };
    const running = !breaks ? [] : scene === "restart" ? (now >= cut + NOTICED * 1000 ? [restart] : []) : victims.map((name, n): Recovery & { reached?: string } => {
      const steps = (scene === "hand" ? HAND : scene === "both" ? BOTH : scene === "cut" ? CUT : SLOW)[n]!.map((at, i) => ({ step: NAMES[i]!, ms: cut + at * 1000 }))
        .filter((s, i) => now >= s.ms && i < (scene === "stuck" || scene === "back" ? 2 : scene === "broken" ? 5 : 7));
      const alive = scene === "back" && now >= cut + RETURNS * 1000;
      const gaveUp = alive || ((scene === "stuck" || scene === "broken") && now >= cut + GIVES_UP * 1000), has = (step: string) => steps.some((s) => s.step === step);
      return {
        id: `rec_${cut + n}`, machine: name, from: "worker-0", to: !has("choosing") ? null : scene === "both" && since(TOO.chosen) ? "worker-0" : "worker-1",
        point: has("choosing") ? `pnt_${every(cut - 7000, now, cut)}` : null, result: has("done") ? "done" : gaveUp ? "failed" : "running",
        may_retry: alive, refused: false, called_off: alive, restarted: false,
        ...(scene === "cut" && has("done") ? { heard: { writes: 191, differed: 0 } } : {}),
        reason: alive ? "worker-0 is alive again, so its power was not cut and nothing was restored" : !gaveUp ? null
          : scene === "broken" ? `the machine did not start from pnt_${every(cut - 7000, now, cut)}: the snapshot is damaged`
          : "cannot confirm that worker-0 is off, so nothing was restored: `scripts/power off worker-0` failed (exit status: 1): ",
        steps: steps.map((s) => ({ step: s.step, at: iso(s.ms) })),
      };
    }).filter((r) => r.steps.length > 0);

    // Lifeline looks for a point before it does anything, so a mistyped one is refused at once.
    const typo: Recovery = {
      id: `rec_${cut - 3000}`, machine: "shop", from: "worker-0", to: null, point: null, result: "failed", reason: "shop has no ready point pnt_typo",
      may_retry: true, refused: true, called_off: false, restarted: false, steps: [{ step: "fencing", at: iso(cut - 3000) }],
    };
    if (scene === "hand" && now >= cut - 3000 && !past.some((p) => p.id === typo.id)) past.push(typo);

    const returned = scene === "back" && running.some((r) => r.result === "failed");
    const dead = scene !== "hand" && scene !== "restart" && running.length > 0 && !returned && !(scene === "both" && since(TOO.alive)) && (scene !== "cut" || since(VIRTAX)), off = running.some((r) => r.to !== null);
    const back = scene === "hand" ? 20_000 : scene === "both" ? 55_000 : 14_000;
    const protectedOnes = victims.map((name) => {
      const r = running.find((r) => r.machine === name), done = r?.result === "done", moved = done || r?.steps.at(-1)?.step === "rerouting";
      const at = !breaks ? every(began - 3000, now) : returned && now > cut + 14_000 ? every(cut + 14_000, now) : done && now > cut + back ? every(cut + back, now) : every(cut - 7000, now, cut);
      // The old copy's record is gone, and the new copy isn't there yet.
      const nowhere = r?.steps.at(-1)?.step === "restoring";
      return machine(name, moved ? (scene === "both" ? "worker-0" : "worker-1") : nowhere ? null : "worker-0", at, { strict: scene === "cut", state: r?.result === "failed" ? (returned ? "protected" : "failed") : r?.result === "running" ? "recovering" : "protected" });
    });
    const stopped = scene === "stopped" && now >= cut && now < cut + 20_000;
    if (scene === "stopped") {
      const at = stopped ? every(cut - 7000, now, cut) : every(now < cut ? cut - 7000 : cut + 20_000, now);
      protectedOnes[0] = machine("shop", stopped ? null : "worker-0", at, stopped ? { state: "unprotected" } : {});
    }
    if (scene === "twins") {
      protectedOnes[0] = machine("shop", null, every(began - 3000, now, began), {
        state: "unprotected", warning: "2 protected machines have this name, so Lifeline protects none of them. Next: rename all but one, or take the label resurgo/protect off them",
      });
    }
    /** Resurgo's own check of each server, once a second. worker-0 answers none from the power cut on. */
    const heard = (until = now) => iso(began + Math.floor((Math.min(now, until) - began) / 1000) * 1000);
    const silent = breaks && scene !== "hand" && now >= cut && !returned && !(scene === "restart" && now >= cut + BOOTED * 1000) && !(scene === "both" && since(TOO.answers));
    // The power control knows of a power cut at once. In "back" only the network fails, and in "stuck" the control doesn't answer.
    const pulled = now >= cut + 400 && (scene === "cut" || scene === "two" || scene === "broken" || (scene === "restart" && now < cut + 3000) || (scene === "both" && !since(TOO.on)));
    const power = pulled || (off && scene !== "both") ? "off" : scene === "stuck" && now >= cut ? "unknown" : "on";
    const worker = (name: string) => ({ name, health: "alive", power: "on", last_heard_at: heard() });
    api.status({
      body: scene === "empty" ? { machines: [machine("scratch", "worker-0", null)], workers: [worker("worker-0"), worker("worker-1")] }
        : scene === "many" ? {
          workers: [0, 1, 2, 3].map((n) => worker(`worker-${n}`)),
          machines: ["api", "billing", "cache", "ledger", "mail", "orders", "search", "shop", "scratch", "spare"].map((name, n) =>
            machine(name, `worker-${n % 4}`, n > 7 ? null : every(began - n * 600 - 3000, now), name === "ledger" ? { strict: true } : {})),
        } : scene === "both" ? {
          machines: protectedOnes,
          workers: [
            { name: "worker-0", health: dead ? "dead" : "alive", power, last_heard_at: heard(silent ? cut : now) },
            !since(TOO.cut) ? worker("worker-1")
              : { name: "worker-1", health: since(TOO.dead) ? "dead" : "alive", power: since(TOO.cut + 0.7) ? "off" : "on", last_heard_at: heard(cut + TOO.cut * 1000) },
          ],
        } : {
          machines: [...protectedOnes, machine("ledger", "worker-1", every(began - 3000, now), { strict: true }), machine("scratch", "worker-0", null)],
          workers: [{ name: "worker-0", health: dead ? "dead" : "alive", power, last_heard_at: heard(silent ? cut : now) }, worker("worker-1")],
        },
    });
    for (const r of running) if (r.result !== "running" && !past.some((p) => p.id === r.id)) past.push(r);
    // Each round starts as if someone had chosen to go on without the old memory.
    for (const p of past) if (p.restarted && !running.some((r) => r.id === p.id)) p.may_retry = true;
    api.recoveries({ body: [...running, ...past.filter((p) => !running.some((r) => r.id === p.id))] });

    for (const r of running) {
      const last = r.result === "failed" ? "gave up" : r.steps.at(-1)!.step;
      if (told.has(r.id + last)) continue;
      told.add(r.id + last);
      const news = { at: iso(now), machine: r.machine, worker: r.from, recovery: r.id };
      if (r.result === "failed") api.send({ ...news, kind: "alert", detail: r.reason });
      else api.send({ ...news, kind: "recovery_step", detail: last });
      console.log(`${((now - cut) / 1000).toFixed(2).padStart(6)} s  ${r.machine}: ${last}`);
    }
  };
  tick();
  setInterval(tick, 20);
  console.log(`Sample status API (${scene}) on ${await api.start(Number(process.env.PORT ?? 7600))}.`);
}

if (import.meta.main) {
  const asked = process.argv[2] ?? "cut";
  const scene = SCENES.find((s) => s === asked);
  if (!scene) throw new Error(`There is no scene called ${asked}. Choose from: ${SCENES.join(", ")}.`);
  await replay(scene);
}
