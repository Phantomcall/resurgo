/** Turns what the cluster says into what the scene shows, and moves from one to the other at a pace the eye can follow. */
import type { Live } from "../live/connection.ts";
import type { Machine, Worker } from "../live/contract.ts";
import { isOff, lostMemory, newest, serverOf } from "../live/view.ts";
import { type Mark, machineWords, snapshotWords, workerWords } from "../words.ts";

export const TOWERS = 4, SLOTS = 6, GHOSTS = 4;
/** seed, how far its memory has run, how much of it is lit, and 1 for protected or 2 for not */
export type Block = [seed: number, mem: number, lit: number, kind: number];
export type Place = [tower: number, slot: number];
export type Ghost = { block: Block; from: Place; to: Place; at: number };
export type Frame = {
  towers: { power: number; crown: number; beacon: number; ember: number; pulse: number }[];
  /** Blocks of floors per tower, the same for all so a machine keeps its size when it moves. Between two whole numbers while making room. */
  slots: number;
  blocks: Block[];
  pool: Block[];
  ghosts: Ghost[];
  still: number; dim: number; fog: number; orbit: number;
  /** 0 looks at the towers, 1 looks down into the pool. */
  down: number;
};
export type Label = { id: string; tower: number; slot: number; kind: "worker" | "machine" | "snapshot"; name: string; mark: Mark; text: string };
export type View = { live: Live; now: number; ages: boolean; down: boolean };

type Body = {
  /** `kept` is the seed of its snapshot. The two differ from when the machine loses its memory until it has it back, or has a snapshot of the new one. */
  seed: number; kept: number; tower: number; slot: number; mem: number; offset: number;
  snapAt: number | null; snapMem: number; lit: number;
  /** The latest restart that the picture shows. */
  lost: string | null;
  path: { from: Place; to: Place; at: number } | null;
};
const CROSSING = 2.2; // seconds
const ARRIVES = 0.62; // of the crossing, then the block lights up

export const clamp = (x: number) => Math.min(1, Math.max(0, x));
const ease = (x: number) => { const c = clamp(x); return c * c * (3 - 2 * c); };
const swing = (x: number) => { const c = clamp(x); return c < 0.5 ? 4 * c ** 3 : 1 - (-2 * c + 2) ** 3 / 2; };
const dark = (): Block => [0, 0, 0, 0];
function seedOf(name: string) {
  let h = 2166136261;
  for (const c of name) h = Math.imul(h ^ c.charCodeAt(0), 16777619);
  return ((h >>> 0) % 9973) / 100 + 1;
}

export class Director {
  private bodies = new Map<string, Body>();
  private towers: Frame["towers"] = [];
  private slots = 3;
  private shown = 3;
  private zero: number | null = null;
  private p = { still: 0, dim: 0, fog: 1, orbit: 0, down: 0 };
  private fresh = true;

  /** `down` is where the last picture was looking, so the camera doesn't jump. */
  constructor(down = 0) { this.p.down = [0, 0.5, 1].find((n) => Math.abs(n - down) < 0.3) ?? 0; }

  /** `jump` skips the movement, for people who asked for less of it. */
  update({ live, now, ages, down }: View, dt: number, jump = false): { frame: Frame; labels: Label[] } {
    const status = live.status;
    const workers = [...(status?.workers ?? [])].sort((a, b) => a.name.localeCompare(b.name)).slice(0, TOWERS);
    const machines = [...(status?.machines ?? [])].sort((a, b) => a.name.localeCompare(b.name));
    const known = live.link === "live";
    const go = (value: number, target: number, up: number, down = up) =>
      jump ? target : value < target ? Math.min(target, value + dt / up) : Math.max(target, value - dt / down);

    if (status && this.zero === null) this.zero = now;
    const clock = (at: number) => 100 + (at - (this.zero ?? now)) / 1000;

    this.place(machines, workers, live);
    const seen = new Set(machines.map((m) => m.name));
    for (const name of this.bodies.keys()) if (!seen.has(name)) this.bodies.delete(name);

    const count = Math.max(workers.length, status ? 1 : 2);
    this.towers.length = Math.min(this.towers.length, count);
    while (this.towers.length < count) this.towers.push({ power: 0, crown: 0, beacon: 0, ember: 0, pulse: 9 });
    this.towers.forEach((t, i) => {
      const w = workers[i], alive = w?.health === "alive";
      const first = this.fresh && status !== null;
      t.power = first ? Number(alive) : go(t.power, Number(alive), 1.2, 0.7);
      t.crown = first ? Number(alive) : go(t.crown, Number(alive), 1.2, 0.2);
      t.beacon = go(t.beacon, w && !alive ? 1 : 0, 0.5);
      // Not confirmed off means it may still be running, so its lights don't go out completely.
      t.ember = go(t.ember, w && !alive && w.power !== "off" ? 1 : 0, 0.5, 0.35);
      t.pulse = Math.min(9, t.pulse + dt);
    });

    const blocks = Array.from({ length: TOWERS * SLOTS }, dark), pool = Array.from({ length: TOWERS * SLOTS }, dark);
    const ghosts: Ghost[] = [];
    const labels: Label[] = [];
    const lost = new Set<string>();
    let moving = false;

    for (const m of machines) {
      const b = this.bodies.get(m.name);
      if (!b) continue; // no room to draw it: the list still has it
      const home = workers[b.tower];
      const kind = m.state === "unprotected" ? 2 : 1, off = isOff(m);
      if (m.last_ready_at !== b.snapAt) {
        if (m.last_ready_at !== null) {
          b.snapMem = b.offset + clock(m.last_ready_at);
          b.kept = b.seed;
          if (b.snapAt !== null) this.towers[b.path?.to[0] ?? b.tower]!.pulse = 0;
        }
        b.snapAt = m.last_ready_at;
      }
      const restart = lostMemory(m.name, live.recoveries);
      if (restart) {
        lost.add(m.name);
        if (b.lost !== restart.id) { b.lost = restart.id; b.seed = seedOf(restart.id); b.lit = 0; } // other windows than its reflection
      } else if (newest(m.name, live.recoveries)?.result === "done") b.seed = b.kept; // also when it came back on the same server
      const target = this.destination(m, live, workers);
      if (target !== -1 && target !== b.tower && !b.path) this.depart(b, target, jump || b.snapAt === null);
      if (b.path) {
        b.path.at = jump ? 1 : b.path.at + dt / CROSSING;
        if (b.path.at >= 1) {
          [b.tower, b.slot] = b.path.to;
          b.path = null;
          b.seed = b.kept;
          b.offset = b.snapMem - clock(now); // its memory goes on from the snapshot
        }
      } else if (home?.health === "alive" && !off) b.mem = jump && b.snapAt !== null ? b.snapMem : b.offset + clock(jump ? this.zero! : now);
      b.lit = this.fresh || jump ? Number(!off) : go(b.lit, Number(!off), 1.2);

      const copy: Block = [b.kept, b.snapMem, 1, 1];
      let at: Place = [b.tower, b.slot], starting = false, wet = b.snapAt !== null;
      if (b.path) {
        moving = true;
        const { from, to } = b.path;
        if (b.path.at < ARRIVES) {
          ghosts.push({ block: copy, from, to, at: swing(b.path.at / ARRIVES) });
          wet = false;
        } else {
          at = to; starting = true;
          pool[to[0] * SLOTS + to[1]] = copy;
          blocks[to[0] * SLOTS + to[1]] = [b.kept, b.snapMem, off ? 0 : clamp((b.path.at - ARRIVES) / (1 - ARRIVES)), kind];
        }
      } else {
        blocks[b.tower * SLOTS + b.slot] = [b.seed, b.mem, b.lit, kind];
        if (wet) pool[b.tower * SLOTS + b.slot] = copy;
      }
      starting ||= m.state === "recovering" && live.recoveries.some((r) => r.machine === m.name && r.result === "running" && r.to === workers[at[0]]?.name && r.to !== r.from);
      const words = known ? machineWords(m, workers[at[0]], starting, live.recoveries) : { mark: "wait" as const, text: "Not known" };
      labels.push({ id: `m:${m.name}:${at[0]}`, tower: at[0], slot: at[1], kind: "machine", name: m.name, ...words });
      const old = wet ? (ages && known ? snapshotWords(m, now, workers[at[0]], live.recoveries) : { mark: "none" as const, text: "Snapshot" }) : null;
      if (old) labels.push({ id: `s:${m.name}:${at[0]}`, tower: at[0], slot: at[1], kind: "snapshot", name: "", ...old });
    }
    workers.forEach((w, tower) => labels.push({
      id: `w:${w.name}`, tower, slot: -1, kind: "worker", name: w.name, ...(known ? workerWords(w, live) : { mark: "wait", text: "Not known" }),
    }));

    const dead = new Set(workers.filter((w) => w.health === "dead").map((w) => w.name));
    const recovering = known && live.recoveries.some((r) => r.result === "running" && r.steps.length > 0);
    const trouble = moving || recovering || (known && machines.some((m) => (m.state === "failed" && (isOff(m) || !lost.has(m.name))) || (m.state !== "unprotected" && m.worker !== null && dead.has(m.worker))));
    this.shown = this.fresh ? this.slots : go(this.shown, this.slots, 0.8);
    this.p.still = go(this.p.still, Number(trouble), 0.9, 1.4);
    this.p.dim = go(this.p.dim, Number(trouble), 1.4, 2.2);
    this.p.orbit = go(this.p.orbit, Number(moving || recovering), 7.5, 5);
    this.p.fog = go(this.p.fog, known || down ? 0 : 1, 1.6, 2.4);
    this.p.down = go(this.p.down, Number(down), 1.1);
    if (status) this.fresh = false;

    const { still, dim, fog, orbit, down: look } = this.p;
    return {
      frame: {
        towers: this.towers, slots: this.shown, blocks, pool, ghosts: ghosts.slice(0, GHOSTS),
        still: ease(still), dim: ease(dim), fog: ease(fog), orbit: ease(orbit), down: swing(look),
      },
      labels,
    };
  }

  /** Where the machine is, or is being started. */
  private destination(m: Machine, live: Live, workers: Worker[]) {
    const r = live.recoveries.find((r) => r.machine === m.name && r.result === "running" && r.to && r.steps.some((s) => s.step === "restoring"));
    const name = r?.to ?? serverOf(m, live.recoveries);
    return workers.findIndex((w) => w.name === name);
  }
  private depart(b: Body, tower: number, now: boolean) {
    const taken = this.taken(tower, b);
    const slot = [b.slot, ...Array.from({ length: SLOTS }, (_, n) => n)].find((s) => !taken.has(s)) ?? b.slot;
    this.slots = Math.max(this.slots, slot + 1);
    if (now) { b.tower = tower; b.slot = slot; b.lit = 0; b.seed = b.kept; } else b.path = { from: [b.tower, b.slot], to: [tower, slot], at: 0 };
  }
  private taken(tower: number, but?: Body) {
    return new Set([...this.bodies.values()].filter((b) => b !== but).flatMap((b) => {
      const at: Place = b.path?.to ?? [b.tower, b.slot];
      return at[0] === tower ? [at[1]] : [];
    }));
  }
  /**
   * Gives new machines their floors. Protected ones go low, where their reflection can be seen, and take
   * a height no other tower uses, so there is a gap waiting for them on the far side. The others go on top.
   */
  private place(machines: Machine[], workers: Worker[], live: Live) {
    const index = (m: Machine) => workers.findIndex((w) => w.name === serverOf(m, live.recoveries));
    const fresh = machines.filter((m) => !this.bodies.has(m.name) && index(m) !== -1);
    if (!fresh.length) return;
    const covered = machines.filter((m) => index(m) !== -1 && m.state !== "unprotected").length;
    this.slots = Math.min(SLOTS, Math.max(this.slots, Math.min(covered, 4), ...workers.map((_, t) => machines.filter((m) => index(m) === t).length)));
    const bare = (m: Machine) => Number(m.state === "unprotected");
    for (const m of [...fresh].sort((a, b) => bare(a) - bare(b) || index(a) - index(b))) {
      const tower = index(m), mine = this.taken(tower);
      const across = new Set(workers.flatMap((_, t) => (t === tower ? [] : [...this.taken(t)])));
      const free = Array.from({ length: SLOTS }, (_, n) => n).filter((s) => !mine.has(s));
      const slot = (m.state === "unprotected" ? free.filter((s) => s < this.slots).at(-1) : free.find((s) => !across.has(s) && s < this.slots)) ?? free[0];
      if (slot === undefined) continue;
      this.slots = Math.max(this.slots, slot + 1);
      this.bodies.set(m.name, { seed: seedOf(m.name), kept: seedOf(m.name), lost: null, tower, slot, mem: 100, offset: 0, snapAt: null, snapMem: 100, lit: 0, path: null });
    }
  }
}
