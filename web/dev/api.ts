/**
 * A stand-in for Jason's status API, for building the control room before the real one exists.
 *
 *   npm run api            a power cut at its real speed, with the times of 26 December (run 044641), every 40 seconds
 *   npm run api -- two     the same cut, but the server had two protected machines
 *   npm run api -- stuck   the power-off can't be confirmed, so nothing is restored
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

/** Seconds after the power cut. Each time is when a step began, as Lifeline will save it. */
const CUT: [step: string, at: number][] = [
  ["suspected", 8.79], // virtax says the worker is dead
  ["fencing", 10.79], // two seconds later it still is. This one time is not in the log: it is 8.79 plus the wait.
  ["choosing", 10.854], // power confirmed off
  ["retiring", 10.856],
  ["restoring", 10.888],
  ["rerouting", 11.065],
  ["done", 11.17], // first good answer
];
const CALM = 6;
const AGAIN = 40;
const SCENES = ["cut", "two", "stuck", "calm", "empty", "many"] as const;
type Scene = (typeof SCENES)[number];
type Recovery = { id: string; machine: string; from: string; to: string | null; point: string | null; result: string; steps: { step: string; at: string }[] };

async function replay(scene: Scene) {
  const api = fakeApi();
  const iso = (ms: number) => new Date(ms).toISOString();
  const began = Date.now();
  const past: Recovery[] = [];
  const told = new Set<string>();
  const machine = (name: string, worker: string, at: number | null, change = {}) =>
    ({ name, worker, state: at === null ? "unprotected" : "protected", last_ready_point: at === null ? null : `pnt_${at}`, last_ready_at: at === null ? null : iso(at), strict: false, warning: null, ...change });
  /** A snapshot every five seconds, ready a little later. Nothing new after `until`. */
  const every = (from: number, now: number, until = now) => from + Math.floor((Math.min(now, until) - from) / 5000) * 5000;

  const tick = () => {
    const now = Date.now();
    const round = Math.floor((now - began) / 1000 / AGAIN);
    const cut = began + (round * AGAIN + CALM) * 1000;
    const breaks = scene === "cut" || scene === "two" || scene === "stuck";
    const victims = scene === "two" ? ["mail", "shop"] : ["shop"];

    // With two machines, the second one starts its own steps after the first has moved.
    const running = !breaks ? [] : victims.map((name, n): Recovery & { reached?: string } => {
      const steps = CUT.filter(([step]) => scene !== "stuck" || step === "suspected" || step === "fencing")
        .map(([step, at]) => ({ step, ms: cut + (at + (n && at > 10.86 ? 0.4 : 0)) * 1000 })).filter((s) => now >= s.ms);
      const gaveUp = scene === "stuck" && now >= cut + 12_000, has = (step: string) => steps.some((s) => s.step === step);
      return {
        id: `rec_${String(round * victims.length + n + 1).padStart(4, "0")}`, machine: name, from: "worker-0", to: has("choosing") ? "worker-1" : null,
        point: has("choosing") ? `pnt_${every(cut - 7000, now, cut)}` : null, result: has("done") ? "done" : gaveUp ? "failed" : "running",
        steps: steps.map((s) => ({ step: s.step, at: iso(s.ms) })),
      };
    }).filter((r) => r.steps.length > 0);

    const dead = running.length > 0, off = running.some((r) => r.to !== null);
    const protectedOnes = victims.map((name) => {
      const r = running.find((r) => r.machine === name), done = r?.result === "done", moved = done || r?.steps.at(-1)?.step === "rerouting";
      const at = !breaks ? every(began - 3000, now) : done && now > cut + 13_000 ? every(cut + 13_000, now) : every(cut - 7000, now, cut);
      return machine(name, moved ? "worker-1" : "worker-0", at, { state: r?.result === "failed" ? "failed" : r?.result === "running" ? "recovering" : "protected" });
    });
    const worker = (name: string) => ({ name, health: "alive", power: "on" });
    api.status({
      body: scene === "empty" ? { machines: [machine("scratch", "worker-0", null)], workers: [worker("worker-0"), worker("worker-1")] }
        : scene === "many" ? {
          workers: [0, 1, 2, 3].map((n) => worker(`worker-${n}`)),
          machines: ["api", "billing", "cache", "ledger", "mail", "orders", "search", "shop", "scratch", "spare"].map((name, n) =>
            machine(name, `worker-${n % 4}`, n > 7 ? null : every(began - n * 600 - 3000, now), name === "ledger" ? { strict: true } : {})),
        } : {
          machines: [...protectedOnes, machine("ledger", "worker-1", every(began - 3000, now), { strict: true }), machine("scratch", "worker-0", null)],
          workers: [{ name: "worker-0", health: dead ? "dead" : "alive", power: !dead ? "on" : off ? "off" : "unknown" }, worker("worker-1")],
        },
    });
    for (const r of running) if (r.result !== "running" && !past.some((p) => p.id === r.id)) past.push(r);
    api.recoveries({ body: [...running, ...past.filter((p) => !running.some((r) => r.id === p.id))] });

    for (const r of running) {
      const last = r.result === "failed" ? "gave up" : r.steps.at(-1)!.step;
      if (told.has(r.id + last)) continue;
      told.add(r.id + last);
      const news = { at: iso(now), machine: r.machine, worker: r.from, recovery: r.id };
      if (r.result === "failed") api.send({ ...news, kind: "alert", detail: `${r.from} could not be confirmed off, so ${r.machine} was not restored` });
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
