/** What the screen says, worked out from the API's answers. No layout and no colour here. */
import type { Live } from "./connection.ts";
import { STEPS, type Machine, type Recovery, type Step, type Worker } from "./contract.ts";

/** The cluster's time now, or its time at the last news if contact is lost. Ages must not keep growing by guesswork. */
export function clusterNow(live: Live, now: number): number {
  return (live.link === "lost" && live.heardAt !== null ? live.heardAt : now) + live.clockAhead;
}

/** Seconds since the machine's last ready snapshot. Null when it has none. */
export function snapshotAge(machine: Machine, clusterTime: number): number | null {
  return machine.last_ready_at === null ? null : Math.max(0, clusterTime - machine.last_ready_at) / 1000;
}

/** Seconds since the server last answered Resurgo's check. Null when nobody knows. */
const unheardFor = (w: Worker, live: Live) =>
  w.last_heard_at === null || live.heardAt === null ? null : ((live.saidAt ?? live.heardAt + live.clockAhead) - w.last_heard_at) / 1000;

/** The power is asked for every second, so it says more, and sooner, than silence. But a server that has only just answered isn't off, whatever its power control says. */
const QUIET = 2;
/** The server has no power, and virtax hasn't noticed: it still calls it alive for 7 to 15 seconds. */
export const lostPower = (w: Worker, live: Live) => w.health === "alive" && w.power === "off" && (unheardFor(w, live) ?? QUIET) >= QUIET;
/** The server as it is. Without power it is down, even while virtax calls it alive. */
export const asItIs = (w: Worker, live: Live): Worker => (lostPower(w, live) ? { ...w, health: "dead" } : w);

/** Checks come every second. This leaves room for one that got lost. */
export const SILENT = 4;
/** Seconds since a server that virtax still calls alive last answered. Null while it answers, or when nobody knows. */
export function silentFor(w: Worker, live: Live): number | null {
  const silent = unheardFor(w, live);
  return w.health === "alive" && !lostPower(w, live) && silent !== null && silent >= SILENT ? silent : null;
}

/** Someone ran `resurgo restore`. No server had to die for it, so it starts at the second step. */
export const byHand = (r: Pick<Recovery, "steps">) => r.steps.length > 0 && !r.steps.some((s) => s.step === "suspected");

const LEFT_THERE = / is alive again, (so its power was not cut|but Lifeline had asked for its power to be cut)/;
export type Ending = "running" | "back" | "refused" | "called off" | "restarted" | "failed";
/** How a recovery ended. Only `failed` left a machine that should have been moved and wasn't. */
export function ending(r: Recovery): Ending {
  if (r.result !== "failed") return r.result === "done" ? "back" : "running";
  if (r.refused) return "refused";
  if (r.restarted) return "restarted";
  // Lifeline doesn't set the field when it had already asked for a power cut, but it left the machine there all the
  // same. Then only the words say so, as in records from before it had the field.
  return r.called_off || (r.may_retry && LEFT_THERE.test(r.reason ?? "")) ? "called off" : "failed";
}
/** The machine stays down, or stays without its memory and new snapshots, until a person does something. */
export const needsPerson = (r: Recovery) => (ending(r) === "failed" || ending(r) === "restarted") && !r.may_retry;

export type StepView = {
  step: Step;
  state: "finished" | "current" | "stopped" | "waiting";
  /** Seconds from the start of the recovery to the start of this step. */
  after: number | null;
  /** Seconds this step has taken so far, or took. `done` takes no time. */
  took: number | null;
};
export type RecoveryView = { total: number; steps: StepView[] };

/** Each step with its timings. A step ends when the next one begins. */
export function timings(recovery: Recovery, clusterTime: number): RecoveryView {
  const at = new Map(recovery.steps.map((s) => [s.step, s.at]));
  const times = [...at.values()];
  const start = Math.min(...times);
  const last = Math.max(...times);
  const running = recovery.result === "running";
  const end = running ? Math.max(last, clusterTime) : last;
  const steps = STEPS.flatMap((step, n): StepView | [] => {
    if (step === "suspected" && byHand(recovery)) return [];
    const began = at.get(step);
    if (began === undefined) return { step, state: "waiting", after: null, took: null };
    const after = (began - start) / 1000;
    if (step === "done") return { step, state: "finished", after, took: 0 };
    const next = STEPS.slice(n + 1).map((s) => at.get(s)).find((t) => t !== undefined);
    if (next !== undefined) return { step, state: "finished", after, took: (next - began) / 1000 };
    // A failed recovery doesn't say when it gave up, so the time of its last step isn't known.
    return running ? { step, state: "current", after, took: (end - began) / 1000 } : { step, state: "stopped", after, took: null };
  });
  return { total: times.length ? (end - start) / 1000 : 0, steps };
}

const began = (r: Recovery) => Math.min(...r.steps.map((s) => s.at));

/**
 * Someone has switched the server on again, but virtax doesn't call it alive yet. Lifeline made sure that it was off, and
 * now it has power. If it has answered since then and stopped again, that is a new fault.
 */
export function switchedOn(w: Worker, live: Live): boolean {
  if (w.health !== "dead" || w.power !== "on") return false;
  const last = live.recoveries.filter((r) => r.from === w.name && r.steps.length > 0 && !byHand(r)).sort((a, b) => began(b) - began(a))[0];
  const off = last?.steps.find((s) => s.step === "choosing")?.at;
  return off !== undefined && (w.last_heard_at === null || w.last_heard_at < off || unheardFor(w, live)! < SILENT);
}

/** The server that was to get the machine has died too. Lifeline then takes another one, and if there is none, it waits until one is back. */
export function targetDied(r: Recovery, live: Live): boolean {
  const target = r.result === "running" ? live.status?.workers.find((w) => w.name === r.to) : undefined;
  return target !== undefined && asItIs(target, live).health === "dead";
}

/** The machine's latest record. A refused request changed nothing, so it doesn't count. */
export const newest = (machine: string, recoveries: Recovery[]): Recovery | null =>
  recoveries.filter((r) => r.machine === machine && r.steps.length > 0 && ending(r) !== "refused").sort((a, b) => began(b) - began(a))[0] ?? null;

/** Set while the machine runs without its old memory and a person still has to choose what to do. Any later recovery settles it. */
export function lostMemory(machine: string, recoveries: Recovery[]): Recovery | null {
  const last = newest(machine, recoveries);
  return last && ending(last) === "restarted" && needsPerson(last) ? last : null;
}

/** Where to show the machine. While it is on no server, that is the one its latest recovery left it on, if there is one. */
export function serverOf(m: Machine, recoveries: Recovery[]): string | null {
  const last = m.worker === null ? newest(m.name, recoveries) : null;
  return m.worker ?? (last?.result === "done" ? last.to : last?.from) ?? null;
}

/** It has the label, but Lifeline can't protect it: two machines share the name. Both may run, so it has no server here. The warning says why. */
export const blocked = (m: Machine) => m.state === "unprotected" && m.warning !== null;

/** It is on no server, and Resurgo isn't bringing it back. */
export const isOff = (m: Machine) => m.worker === null && m.state !== "recovering" && !blocked(m);

/** Recoveries to show now: all that are running, or the latest one if none is. */
export function showing(recoveries: Recovery[]): Recovery[] {
  const started = recoveries.filter((r) => r.steps.length > 0).sort((a, b) => began(b) - began(a));
  const running = started.filter((r) => r.result === "running");
  return running.length ? running : started.slice(0, 1);
}
