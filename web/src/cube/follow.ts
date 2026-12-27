/** What the cube has to know, read from the cluster's answers. No movement and no drawing here. */
import type { Live } from "../live/connection.ts";
import type { Machine } from "../live/contract.ts";
import { byHand, isOff, lostMemory, newest, serverOf, silentFor } from "../live/view.ts";
import { type Mark, age, list, machineWords, snapshotWords } from "../words.ts";

export type View = {
  live: Live; now: number; ages: boolean;
  /** Look down into the water, for the pages to read. */
  down: boolean;
  /** Only in a replay: the server that has lost its power while virtax doesn't know it yet. */
  unseen?: string | null;
};
export type Words = { name: string; mark: Mark; text: string };
export type Facts = {
  /** False until the cluster has answered once. */
  known: boolean;
  /** `unsure` means no contact, a server that doesn't answer, or a restore by hand. The cube waits and guesses nothing. */
  power: "on" | "off" | "unsure";
  /** Up to when everything is saved, on the cluster's clock. Null when nothing is. */
  saved: number | null;
  /** False when it runs again without its old memory, because someone chose that. */
  whole: boolean;
  /** The words above the cube, and those beside its copy in the water. */
  top: Words | null;
  low: Omit<Words, "name"> | null;
};

/**
 * The cube is the memory of the machines that Resurgo protects. When something happens to some of them, it is about those.
 * If nothing is protected it shows whether the servers run, and there is nothing in the water.
 */
export function facts({ live, now, ages, unseen }: View): Facts {
  const { status, recoveries } = live, contact = live.link === "live";
  if (!status) return { known: false, power: "unsure", saved: null, whole: true, top: null, low: null };

  const server = (m: Machine) => status.workers.find((w) => w.name === m.worker);
  const recovery = (m: Machine) => recoveries.find((r) => r.machine === m.name && r.result === "running" && r.steps.length > 0);
  const broken = (m: Machine) => {
    const r = recovery(m);
    if (m.state === "unprotected" && isOff(m)) return false; // someone stopped it
    return isOff(m) || (m.worker !== null && m.worker === unseen) || server(m)?.health === "dead" || m.state === "failed" || lostMemory(m.name, recoveries) !== null || (r ? !byHand(r) : m.state === "recovering");
  };
  const quiet = (m: Machine) => { const w = server(m); return w !== undefined && silentFor(w, live) !== null; };
  const covered = status.machines.filter((m) => m.state !== "unprotected"), all = covered.length ? covered : status.machines;
  const down = all.filter(broken), moving = all.filter(recovery), silent = all.filter(quiet);
  const mine = [down, moving, silent, all].find((group) => group.length) ?? all;
  const dead = status.workers.filter((w) => w.health === "dead" || w.name === unseen);

  const words = (): Omit<Words, "name"> => {
    if (!contact) return { mark: "wait", text: "Not known" };
    if (!mine.length) return dead.length ? { mark: "bad", text: "Dead" } : { mark: "good", text: "Running" };
    const first = mine[0]!, places = [...new Set(mine.flatMap((m) => serverOf(m, recoveries) ?? []))], where = places.length > 2 ? `${places.length} servers` : list(places);
    const r = recovery(first), w = server(first);
    if (r?.to && r.steps.some((s) => s.step === "restoring")) return { mark: "wait", text: `Starting on ${r.to}` };
    if (down.length) return first.state === "failed" || lostMemory(first.name, recoveries) ? machineWords(first, w, false, recoveries) : { mark: "bad", text: where ? `Down with ${where}` : "Down" };
    if (moving.length) return { mark: "wait", text: "Being restored by hand" };
    if (silent.length) return { mark: "wait", text: `No answer from ${w!.name} for ${age(silentFor(w!, live)!)}` };
    if (!covered.length) return { mark: "none", text: mine.every(isOff) ? "Not running" : "Not protected" };
    if (mine.every((m) => m.last_ready_at === null)) return { mark: "wait", text: "No snapshot yet" };
    return mine.some((m) => m.warning) ? { mark: "wait", text: `Running on ${where}, with a warning` } : { mark: "good", text: `Running on ${where}` };
  };

  // Several machines are only as safe as the oldest of their newest snapshots.
  const kept = covered.length ? mine.filter((m) => m.last_ready_at !== null).sort((a, b) => a.last_ready_at! - b.last_ready_at!) : [];
  const names = (mine.length ? mine : status.workers).map((m) => m.name);
  const began = (steps: { at: number }[]) => Math.min(...steps.map((s) => s.at));
  const latest = covered.flatMap((m) => newest(m.name, recoveries) ?? []).sort((a, b) => began(b.steps) - began(a.steps))[0];
  return {
    known: true,
    power: !contact ? "unsure" : down.length || (!mine.length && dead.length) ? "off" : moving.length || silent.length ? "unsure" : "on",
    saved: kept[0]?.last_ready_at ?? null,
    whole: !latest?.restarted,
    top: { name: names.length > 2 ? `${names.length} ${mine.length ? "machines" : "servers"}` : list(names), ...words() },
    low: kept[0] ? (ages && contact ? snapshotWords(kept[0], now, server(kept[0]), recoveries) : { mark: "none", text: "Snapshot" }) : null,
  };
}
