/**
 * Plays a finished recovery again, slowed down so that each step can be followed.
 * It produces the same answers the status API would have given, so the picture and the words
 * come from the same code as the live screen.
 */
import type { Live } from "./live/connection.ts";
import type { Machine, Recovery, Worker } from "./live/contract.ts";

export type Script = {
  /** Seconds on this page. */
  length: number;
  live: (t: number) => Live;
  /** The cluster's time at `t`, in milliseconds. */
  now: (t: number) => number;
  /** False when we don't know how old the snapshots were. */
  ages: boolean;
  recovery: Recovery;
  /** Where each step sits on the slider. */
  marks: number[];
};
type Point = [page: number, real: number];

const LEAD = 2.5, TAIL = 8, SHORTEST = 1.1, LONGEST = 2.4;
const FOR_CROSSING = 2.6;

export function script(group: Recovery[], options: { workers?: string[]; others?: (now: number) => Machine[]; snapshot?: (r: Recovery, now: number) => number; lead?: Point[] } = {}): Script {
  const recovery = group[0]!;
  const events = group.flatMap((r) => r.steps.map((s) => ({ ...s, r }))).sort((a, b) => a.at - b.at);
  const start = events[0]!.at;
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
  const gaveUp = lastReal + 1500;
  points.push([lastPage + TAIL, lastReal + TAIL * 1000]);

  const now = (t: number) => {
    for (let i = 1; i < points.length; i++) {
      const [a, ra] = points[i - 1]!, [b, rb] = points[i]!;
      if (t <= b) return ra + ((t - a) / (b - a)) * (rb - ra);
    }
    return points.at(-1)![1];
  };
  const names = [...new Set([...(options.workers ?? []), ...group.flatMap((r) => (r.to ? [r.from, r.to] : [r.from]))])].sort();

  return {
    length: lastPage + TAIL, now, ages: options.snapshot !== undefined, recovery,
    marks: recovery.steps.map((s) => pageOf.get(s.at)!),
    live(t) {
      const clock = now(t) + 0.5;
      const recoveries = group.map((r): Recovery => {
        const steps = r.steps.filter((s) => s.at <= clock);
        const over = r.result === "failed" ? clock >= gaveUp && steps.length === r.steps.length : steps.some((s) => s.step === "done");
        const has = (step: string) => steps.some((s) => s.step === step);
        return { ...r, steps, to: has("choosing") ? r.to : null, result: over ? (r.result === "failed" ? "failed" : "done") : "running" };
      });
      const workers = names.map((name): Worker => {
        const mine = recoveries.filter((r) => r.from === name && r.steps.length > 0);
        if (!mine.length) return { name, health: "alive", power: "on" };
        return { name, health: "dead", power: mine.some((r) => r.steps.some((s) => s.step === "choosing")) ? "off" : "unknown" };
      });
      const machines = recoveries.map((r): Machine => {
        const moved = r.steps.some((s) => s.step === "rerouting" || s.step === "done") && r.to !== null;
        return {
          name: r.machine, worker: moved ? r.to! : r.from, last_ready_point: r.point,
          state: r.steps.length === 0 || r.result === "done" ? "protected" : r.result === "failed" ? "failed" : "recovering",
          last_ready_at: options.snapshot?.(r, clock) ?? start - 2000, strict: false, warning: null,
        };
      });
      return {
        link: "live", status: { machines: [...machines, ...(options.others?.(clock) ?? [])], workers }, alerts: [], heardAt: clock, clockAhead: 0, problem: null,
        recoveries: recoveries.filter((r) => r.steps.length > 0),
      };
    },
  };
}

/** The recoveries that belong to the same dead server, so they play together. */
export const together = (all: Recovery[], id: string): Recovery[] => {
  const chosen = all.find((r) => r.id === id);
  if (!chosen?.steps.length) return [];
  const began = (r: Recovery) => Math.min(...r.steps.map((s) => s.at));
  return [chosen, ...all.filter((r) => r !== chosen && r.steps.length > 0 && r.from === chosen.from && Math.abs(began(r) - began(chosen)) < 60_000)];
};

/**
 * A real power cut: run 044641 of 26 December 2026, from results/manual-2026-12-26/044641/log.
 * A script did the recovery, before Lifeline existed. It had picked its snapshot already, so "choosing" took no time.
 * One time is not in the log: "fencing" is taken as 2 seconds after "suspected", the wait the script used.
 * Only `shop` was in that run. The other machines are here to show what more than one looks like.
 */
const CUT = Date.parse("2026-12-26T04:47:17.841Z");
export const recorded: Recovery = {
  id: "044641", machine: "shop", from: "worker-0", to: "worker-1", point: "pnt_3", result: "done",
  steps: ([["suspected", 8789], ["fencing", 10_789], ["choosing", 10_854], ["retiring", 10_854], ["restoring", 10_888], ["rerouting", 11_065], ["done", 11_171]] as const)
    .map(([step, after]) => ({ step, at: CUT + after })),
};
const every5 = (from: number, now: number) => from + Math.floor((now - from) / 5000) * 5000;
export const recording = (): Script =>
  script([recorded], {
    lead: [[0, -8789 - 4000], [4, -8789], [8, 0]],
    snapshot: (_, now) => now >= CUT + 13_171 ? every5(CUT + 13_171, now) : Math.min(CUT - 2000, every5(CUT - 2000, now)),
    others: (now) => [
      { name: "ledger", worker: "worker-1", state: "protected", last_ready_point: "pnt_l", last_ready_at: every5(CUT - 3600, now), strict: false, warning: null },
      { name: "mail", worker: "worker-1", state: "protected", last_ready_point: "pnt_m", last_ready_at: every5(CUT - 1900, now), strict: false, warning: null },
      { name: "scratch", worker: "worker-0", state: "unprotected", last_ready_point: null, last_ready_at: null, strict: false, warning: null },
    ],
  });
