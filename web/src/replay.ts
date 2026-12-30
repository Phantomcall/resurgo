/**
 * Plays a finished recovery again, slowed down so that each step can be followed.
 * It produces the same answers the status API would have given, so the picture and the words
 * come from the same code as the live screen.
 */
import type { Live } from "./live/connection.ts";
import { type Machine, type Recovery, STEPS, type Worker } from "./live/contract.ts";
import { byHand, ending } from "./live/view.ts";

export type Script = {
  /** Seconds on this page. */
  length: number;
  live: (t: number) => Live;
  /** The cluster's time at `t`, in milliseconds. */
  now: (t: number) => number;
  /** False when we don't know when every snapshot was taken, so none gets an age. */
  ages: boolean;
  recovery: Recovery;
  /** Where each step sits on the slider. */
  marks: number[];
};
type Point = [page: number, real: number];

const LEAD = 2.5, TAIL = 8, SHORTEST = 1.1, LONGEST = 2.4;
const FOR_CROSSING = 2.6;

export function script(group: Recovery[], options: { workers?: string[]; others?: (now: number) => Machine[]; snapshot?: (r: Recovery, now: number) => number; readyAt?: Live["readyAt"]; lead?: Point[]; cut?: number } = {}): Script {
  const recovery = group[0]!;
  // The chosen machine sets the pace. The steps of the others fall in between, at their own times.
  const events = [...recovery.steps].sort((a, b) => a.at - b.at);
  const start = Math.min(...group.flatMap((r) => r.steps.map((s) => s.at)));
  const points: Point[] = options.lead?.map(([page, real]) => [page, start + real]) ?? [[0, start - LEAD * 1000], [LEAD, start]];
  const pageOf = new Map<number, number>([[start, points.at(-1)![0]]]);
  let crossing = false;
  for (const e of events) {
    const [page, real] = points.at(-1)!;
    if (e.at > real) {
      const next = page + Math.min(LONGEST, Math.max(crossing ? FOR_CROSSING : SHORTEST, (e.at - real) / 1000));
      points.push([next, e.at]);
      pageOf.set(e.at, next);
      crossing = false;
    }
    if (e.step === "restoring") crossing = true;
  }
  const [lastPage, lastReal] = points.at(-1)!;
  // A failed recovery doesn't say when it gave up. Leave its last step up long enough to read.
  const gaveUp = (r: Recovery) => Math.max(...r.steps.map((s) => s.at)) + 1500;
  const tail = Math.max(TAIL, (Math.max(...group.map(gaveUp)) - lastReal) / 1000 + 3);
  points.push([lastPage + tail, lastReal + tail * 1000]);

  const now = (t: number) => {
    for (let i = 1; i < points.length; i++) {
      const [a, ra] = points[i - 1]!, [b, rb] = points[i]!;
      if (t <= b) return ra + ((t - a) / (b - a)) * (rb - ra);
    }
    return points.at(-1)![1];
  };
  // It went back to the server it came from, so the others had died too, or had no room. The record doesn't say which.
  const returned = (r: Recovery) => !byHand(r) && r.to !== null && r.to === r.from;
  const names = [...new Set([...(group.some(returned) ? [] : options.workers ?? []), ...group.flatMap((r) => [r.from ?? [], r.to ?? []].flat())])].sort();

  return {
    length: lastPage + tail, now, ages: options.snapshot !== undefined, recovery,
    marks: recovery.steps.map((s) => pageOf.get(s.at)!),
    live(t) {
      const clock = now(t) + 0.5;
      const recoveries = group.map((r): Recovery => {
        const steps = r.steps.filter((s) => s.at <= clock);
        const over = r.result === "failed" ? clock >= gaveUp(r) && steps.length === r.steps.length : steps.some((s) => s.step === "done");
        const has = (step: string) => steps.some((s) => s.step === step);
        return { ...r, steps, to: has(returned(r) ? "rerouting" : "choosing") ? r.to : null, result: over ? (r.result === "failed" ? "failed" : "done") : "running" };
      });
      const workers = names.map((name): Worker => {
        const mine = recoveries.filter((r) => r.from === name && r.steps.length > 0 && !byHand(r) && ending(r) !== "called off" && !(returned(r) && r.steps.some((s) => s.step === "rerouting")));
        const cut = name === recovery.from && options.cut !== undefined && clock >= options.cut;
        if (!mine.length) return { name, health: "alive", power: cut ? "off" : "on", last_heard_at: null };
        return { name, health: "dead", power: mine.some((r) => r.steps.some((s) => s.step === "choosing")) ? "off" : "unknown", last_heard_at: null };
      });
      const machines = recoveries.map((r): Machine => {
        const moved = r.steps.some((s) => s.step === "rerouting" || s.step === "done") && r.to !== null;
        return {
          name: r.machine, worker: moved ? r.to : r.from, last_ready_point: r.point,
          state: r.steps.length === 0 || r.result === "done" || ending(r) === "called off" ? "protected" : r.result === "failed" ? "failed" : "recovering",
          last_ready_at: options.snapshot?.(r, clock) ?? options.readyAt?.get(r.point ?? "") ?? start - 2000, strict: false, warning: null,
        };
      });
      return {
        link: "live", status: { machines: [...machines, ...(options.others?.(clock) ?? [])], workers }, alerts: [], heardAt: clock, clockAhead: 0, problem: null,
        recoveries: recoveries.filter((r) => r.steps.length > 0),
      };
    },
  };
}

/** Nothing was tried, so there is nothing to show. */
const idle = (r: Recovery) => ending(r) === "refused" || ending(r) === "restarted";

/** The recoveries that belong to the same dead server, so they play together. */
export const together = (all: Recovery[], id: string): Recovery[] => {
  const chosen = all.find((r) => r.id === id);
  if (!chosen?.steps.length || idle(chosen)) return [];
  if (byHand(chosen)) return [chosen];
  const began = (r: Recovery) => Math.min(...r.steps.map((s) => s.at));
  return [chosen, ...all.filter((r) => r !== chosen && r.steps.length > 0 && !byHand(r) && !idle(r) && r.from === chosen.from && Math.abs(began(r) - began(chosen)) < 60_000)];
};

/**
 * A real power cut that Lifeline handled by itself: run cut-085751 of 26 December 2026.
 * The steps are copied from results/manual-2026-12-26-lifeline/cut-085751/recoveries/. The four machines are all
 * that ran: two protected ones, and an unprotected one on each server that the test used to look around.
 *
 * The snapshots come from the same folder's probe files. A machine stops for a moment during a snapshot, and those
 * stops are 5 seconds apart, the last one 1.3 seconds before the cut. The first after the recovery is 14 seconds after it.
 */
const CUT = Date.parse("2026-12-26T08:59:06.422Z");
const moved = (id: string, machine: string, point: string, times: [suspected: string, fencing: string, choosing: string, retiring: string, restoring: string, rerouting: string, done: string]): Recovery => ({
  id, machine, from: "worker-0", to: "worker-1", point, result: "done", reason: null, may_retry: false, refused: false, called_off: false, restarted: false, heard: null,
  steps: times.map((at, n) => ({ step: STEPS[n]!, at: Date.parse(`2026-12-26T08:59:${at}Z`) })),
});
export const recorded: Recovery[] = [
  moved("rec_0001", "shop-0", "pnt_85a55eac801f4b7ad443", ["14.122", "16.624", "16.682", "16.721", "16.746", "17.694", "19.749"]),
  moved("rec_0002", "shop-1", "pnt_5313ed62cf563daea135", ["14.122", "16.624", "16.772", "16.777", "16.809", "17.891", "19.799"]),
];
const every5 = (from: number, now: number) => from + Math.floor((now - from) / 5000) * 5000;
export const recording = (): Script =>
  script(recorded, {
    cut: CUT,
    lead: [[0, -7700 - 3000], [3, -7700], [9, 0]],
    snapshot: (_, now) => now >= CUT + 14_000 ? every5(CUT + 14_000, now) : Math.min(CUT - 1300, every5(CUT - 1300, now)),
    others: () => ["0", "1"].map((n): Machine =>
      ({ name: `eye-${n}`, worker: `worker-${n}`, state: "unprotected", last_ready_point: null, last_ready_at: null, strict: false, warning: null })),
  });
