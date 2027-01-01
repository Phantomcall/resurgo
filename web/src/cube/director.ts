/** Decides what the cube does: it turns the facts into movement and light. No drawing and no words here. */
import { type Beat, type Matrix, type State, beats, copy, layerOf, muddle, play, solved, spin, times, turn, undo } from "./cube.ts";
import type { Facts } from "./follow.ts";
import { FORMATIONS, START } from "./formations.ts";

/**
 * Seconds each formation lasts. It is worked out from the time of the snapshot, so the same snapshot gives the same
 * formation on every screen, after a reload and in a replay. Snapshots that come more often share one.
 */
export const SAVE_EVERY = 15;
/** How high the middle of the cube floats above the water. */
export const HOVER = 2.75;
/** -1 is the solved cube, for when nothing is saved. */
export const formation = (saved: number | null) => (saved === null ? -1 : Math.floor(saved / (SAVE_EVERY * 1000)) % COUNT);

const COUNT = FORMATIONS.length;
const SAVING = 3.3;  // seconds to turn to the next formation
const RETURN = 2.7;  // and the way back after a power cut
const ADMIRE = 5;    // then it stays as it was for a while, so you can see that it is the same
const SNAP = 0.06;   // with less motion: how far the pieces are apart when they snap into place
const CORNER = -0.62; // the turn that shows three sides, in radians. So does every quarter turn from it
const JAM = 0.6;     // how far the last layer gets when the power goes, in radians

const onwards = (from: number, count: number) => Array.from({ length: count }, (_, i) => beats(FORMATIONS[(from + i) % COUNT]!.next)).flat();
/** The turns from one formation to another, the shorter way round the loop. Which way round decides how the middle of a side has turned, and that doesn't show. */
export function way(from: number, to: number): Beat[] {
  if (from === to) return [];
  if (from < 0) return [...beats(START), ...way(0, to)];
  if (to < 0) return undo(way(to, from));
  const ahead = (to - from + COUNT) % COUNT;
  return ahead <= COUNT / 2 ? onwards(from, ahead) : undo(onwards(to, COUNT - ahead));
}
export const shape = (index: number): State => play(solved(), way(-1, index));

const clamp = (x: number, a = 0, b = 1) => Math.min(b, Math.max(a, x));
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const smooth = (x: number) => { const c = clamp(x); return c * c * (3 - 2 * c); };
const swing = (x: number) => (x < 0.5 ? 4 * x ** 3 : 1 - (-2 * x + 2) ** 3 / 2);
const near = (value: number, target: number, speed: number, dt: number) => target + (value - target) * Math.exp(-speed * dt);
const wrap = (a: number) => a - 2 * Math.PI * Math.round(a / (2 * Math.PI));
/** A turn that grinds: five little jerks, each one shorter than the last. */
const grind = (x: number) => { const y = (1 - (1 - clamp(x)) ** 1.7) * 5, i = Math.floor(y); return Math.min(1, (i + smooth((y - i) * 1.9)) / 5); };

type Place = { yaw: number; pitch: number; roll: number; x: number; y: number; z: number };
export type Look = {
  lit: number; red: number; heat: number; flash: number; sweep: number; gap: number; dim: number; rain: number; ambient: number;
  /** How far the dark has spread over the city, and how far the light has come back. */
  out: number; back: number;
  pulse: number; splash: number; poolLit: number; stir: number; sink: number;
  /** Without power: how hard it is trying right now, and how strong the fault is in the picture. */
  surge: number; glitch: number;
  /** By day: how far the threads between the pieces have grown back since the last turn. */
  grow: number;
};
export type Frame = {
  look: Look; memory: number; kept: number; cube: State; pool: State; pose: Matrix; under: Matrix; at: Place; below: Place;
  /** What is turning: the axis, and how far each of its three layers is, in radians. */
  turn: number[];
  /** 0 looks at the cube, 1 looks down into the water. */
  down: number;
};
type Turning = { beat: Beat; time: number; at: number; heavy?: boolean; part?: [from: number, to: number] };
type Job = Omit<Turning, "at"> | (() => void);
/** A piece of a try without power: the layer rests, pushes, sticks, or slips back. */
type Move = { kind: "rest" | "push" | "stick" | "slip"; time: number; from: number; to: number; beat: Beat };

export class Director {
  power = true;
  phase: "running" | "saving" | "dying" | "dead" | "waking" = "running";
  cube = solved();
  /** What the water holds. */
  saved = { index: -1, cube: solved() };
  /** Where the camera is on its way down. Give it to the next director, so the picture doesn't jump. */
  down: number;

  #fresh = true;
  #replay: boolean;
  #since = 0;    // in this phase
  #rest = 0;     // how long this phase lasts at least
  #next = -1;    // the formation it is turning to
  #queue: Job[] = [];
  #beat: Turning | null = null;
  #jam: { beat: Beat; angle: number } | null = null; // the layer that was left half turned
  #trail: Beat[] = [];                               // every turn since the last save, so the way back is exact
  #memory = 20;  // how far the code in the windows has run, and how far it had run at the last save
  #kept = 20;
  #doubt = 1;    // 1 while nobody knows how things are
  #t = 0;
  #slip = 0;     // how far the cube has turned away from its copy in the water
  #fight: { list: Move[]; now: Move | null; t: number; side: number } = { list: [], now: null, t: 0, side: 1 }; // what it tries while there is no power
  #knock = 9;    // seconds since a layer last slipped back
  #whirl = 0.3;
  #calm: number | null = null; // 1 with less motion, and in between while that is switched on or off
  #held = { on: false, yaw: 0, pitch: 0, vx: 0, vy: 0 };
  #pool: Place = { yaw: CORNER, pitch: 0.5, roll: 0, x: 0, y: 0, z: 0 };
  #body: Place = { yaw: CORNER, pitch: 0.5, roll: 0, x: 0, y: 0, z: 0 };
  #look: Look = { lit: 0, red: 0, heat: 0, flash: 0, sweep: 9, gap: 0, dim: 0.55, rain: 0.2, ambient: 0.5, out: -1, back: -1, pulse: 9, splash: 9, poolLit: 0, stir: 0, sink: 0, surge: 0, glitch: 0, grow: 0 };

  constructor(down = 0, replay = false) { this.down = down; this.#replay = replay; }

  /** The formation in the water, by name. */
  get name() { return FORMATIONS[this.saved.index]?.name ?? ""; }

  /** The pointer has hold of the cube. The angles are radians since the last call. */
  hold(on: boolean, yaw = 0, pitch = 0) {
    const h = this.#held;
    h.on = on;
    h.yaw += yaw;
    h.pitch = clamp(h.pitch + pitch, -1.9, 1.1);
    if (on) { h.vx = yaw; h.vy = pitch; }
  }

  /** True when this was already so before the page opened, so there is nothing to act out. */
  #follow({ known, power, saved, whole }: Facts): boolean {
    if (!known) return false;
    const want = formation(saved), first = this.#fresh;
    if (first) {
      this.#fresh = false;
      // It opens with the latest change that the cluster made, so you see at once what the cube does. In a replay the power goes
      // off before that change is done. So it opens with the whole formation, and you can recognise it when it comes back.
      const from = power === "on" && want >= 0 && !this.#replay ? (want + COUNT - 1) % COUNT : want;
      this.cube = shape(from);
      this.saved = { index: from, cube: shape(from) };
    }
    if (power === "off") { this.#cut(); return first; }
    if (power === "unsure") return false;
    if (!this.power) this.#restore(whole ? this.saved.index : want);
    else if (this.phase === "running" && want !== this.saved.index && this.#since >= this.#rest) this.#save(want);
    return false;
  }

  #to(phase: Director["phase"], rest = 0) { this.phase = phase; this.#since = 0; this.#rest = rest; }

  #save(index: number) {
    const list = way(this.saved.index, index), each = Math.min(0.26, clamp(list.length * 0.07, SAVING, 5.5) / list.length);
    this.#queue = [...list.map((beat) => ({ beat, time: each })), () => this.#keep(index)];
    this.#next = index;
    this.#to("saving");
  }

  /** Makes another formation the one to go back to, wherever the cube is now. The way back stays exact. */
  #rebase(index: number) {
    const there = way(this.saved.index, index), before = this.#trail;
    this.#trail = [];
    for (const beat of [...undo(there), ...before]) this.#note(beat);
    this.saved = { index, cube: play(this.saved.cube, there) };
  }

  /** The formation is complete, so the water takes it. */
  #keep(index: number) {
    this.saved = { index, cube: copy(this.cube) };
    this.#kept = this.#memory;
    this.#trail = [];
    Object.assign(this.#look, { pulse: 0, flash: 1 });
    this.#to("running");
  }

  #cut() {
    if (!this.power) return;
    this.power = false;
    Object.assign(this.#look, { out: 0, back: -1, glitch: 1 });
    // It was still turning to a snapshot that is safe already, so that is the one it will come back to.
    if (this.phase === "saving") { this.#rebase(this.#next); this.#look.pulse = 0; }
    // A turn that is under way is finished by its own weight.
    const loose = muddle(7), last = muddle(1)[0]!, one = last.turns[0]!;
    this.#queue = loose.map((beat, i) => ({ beat, time: mix(0.13, 0.5, (i / loose.length) ** 1.6), heavy: true }));
    this.#queue.push({ beat: { axis: last.axis, turns: [{ layer: one.layer, turns: Math.sign(one.turns) }] }, time: 1.3, heavy: true, part: [0, JAM] });
    this.#to("dying");
  }

  /** Back to the last save, or to another one if the old memory is gone for good. */
  #restore(index: number) {
    if (index !== this.saved.index) this.#rebase(index);
    this.power = true;
    Object.assign(this.#look, { back: 0, glitch: 0.8 });
    this.#memory = this.#kept; // it goes on from the save, not from the moment the power went
    const b = this.#beat, back = undo(this.#trail), each = Math.min(0.2, RETURN / Math.max(1, back.length));
    this.#queue = back.map((beat, i) => ({ beat, time: each * mix(1.5, 0.85, Math.min(1, i / 5)) }));
    if (b?.part) { this.#jam = { beat: b.beat, angle: this.#angle(b) }; this.#beat = null; }
    if (this.#jam) this.#queue.unshift({ beat: this.#jam.beat, time: 0.3, part: [this.#jam.angle, 0] });
    this.#jam = null;
    this.#queue.push(() => { Object.assign(this.#look, { pulse: 0, flash: 1.3 }); this.#to("running", ADMIRE); });
    this.#to("waking");
  }

  /** A turn and its opposite, one after the other, are as good as nothing. */
  #note(beat: Beat) {
    const last = this.#trail.at(-1);
    const undoes = last && last.axis === beat.axis && last.turns.length === beat.turns.length &&
      last.turns.every((a) => beat.turns.some((b) => a.layer === b.layer && (a.turns + b.turns) % 4 === 0));
    if (undoes) this.#trail.pop(); else this.#trail.push(beat);
  }

  #land() {
    const b = this.#beat!;
    this.#beat = null;
    if (!b.part) turn(this.cube, b.beat);
    else if (b.part[1]) this.#jam = { beat: b.beat, angle: b.part[1] };
  }

  #turning(dt: number) {
    for (let left = dt; left > 0;) {
      if (!this.#beat) {
        const job = this.#queue.shift();
        if (!job) return;
        if (typeof job === "function") { job(); continue; }
        this.#beat = { ...job, at: 0 };
        if (!job.part) this.#note(job.beat);
      }
      const b = this.#beat, step = Math.min(left, b.time - b.at);
      b.at += step;
      left -= step;
      if (b.at >= b.time - 1e-9) this.#land();
    }
  }

  /** `calm` is for people who asked for less motion: the cube floats up and down in its place, and snaps to every new formation. */
  update(facts: Facts, dt: number, calm = false, down = false): Frame {
    this.#since += dt;
    const still = this.#follow(facts), c = this.#calm = this.#calm === null ? Number(calm) : near(this.#calm, Number(calm), 1.8, dt);
    if (still || calm) {
      if (this.#beat || this.#queue.length) this.#look.gap = Math.max(this.#look.gap, SNAP);
      while (this.#beat || this.#queue.length) { if (this.#beat) this.#land(); else this.#turning(1e-6); }
    } else this.#turning(dt);
    if (this.phase === "dying" && !this.#queue.length && !this.#beat) {
      this.#to("dead");
      const { beat, angle } = this.#jam!;
      this.#fight = { list: [{ kind: "stick", time: 0.35, from: angle, to: angle, beat }, { kind: "slip", time: 0.1, from: angle, to: 0, beat }], now: null, t: 0, side: 1 };
    }
    const { strain, glitch } = this.phase === "dead" && !still && !calm ? this.#struggle(dt) : { strain: this.phase === "dying" ? 0.5 : 0, glitch: 0 };

    const on = this.power, waking = this.phase === "waking", since = this.#since, l = this.#look, g = this.#pool, p = this.#body, h = this.#held;
    const ease = (key: keyof Look, target: number, speed: number) => { l[key] = still ? target : near(l[key], target, speed, dt); };
    const unsure = Number(facts.power === "unsure"), doubt = this.#doubt = still ? unsure : near(this.#doubt, unsure, unsure ? 1.6 : 2.6, dt);
    this.down = calm ? Number(down) : clamp(this.down + (down ? dt : -dt) / 1.1);
    if (!still) { this.#t += dt; if (on) this.#memory += dt * (1 - doubt) * mix(1, 0.4, c); }
    const t = this.#t;

    // The copy in the water never stops floating.
    this.#whirl = still || h.on ? 0 : near(this.#whirl, mix(0.36, 0.12, doubt), 2.5, dt);
    if (!h.on) {
      h.yaw += h.vx * dt * 60;
      h.pitch = clamp(h.pitch + h.vy * dt * 60, -1.9, 1.1) * Math.exp(-0.28 * dt);
      h.vx *= Math.exp(-3.2 * dt);
      h.vy *= Math.exp(-4 * dt);
    }
    const spun = this.#whirl * (1 - c) * dt;
    g.yaw += spun + h.yaw;
    h.yaw = 0;
    // With less motion it doesn't turn. It comes to rest where you see three sides of it, and only floats.
    if (!h.on) g.yaw = near(g.yaw, CORNER + Math.round((g.yaw - CORNER) / (Math.PI / 2)) * (Math.PI / 2), 0.6 * c, dt);
    g.pitch = 0.47 + mix(0.13, 0.03, c) * Math.sin(t * 0.21) + h.pitch;
    g.roll = mix(0.1, 0.02, c) * Math.sin(t * 0.27 + 0.6);
    g.x = mix(0.42, 0, c) * Math.sin(t * 0.31);
    g.y = mix(0.2, 0.24, c) * Math.sin(t * 0.83) + mix(0.05, 0, c) * Math.sin(t * 1.9);
    g.z = mix(0.5, 0, c) * Math.sin(t * 0.24 + 1);

    // The cube floats with it while there is power. Without, it lies in the water. It still turns, but it hesitates,
    // lifts itself a little with every try, and is knocked back when the layer slips.
    this.#knock += dt;
    ease("grow", this.#beat || (this.#jam && Math.abs(this.#jam.angle) > 0.02) ? 0 : 1, this.#beat || this.#jam ? 9 : 1.5);
    l.surge = still ? 0 : near(l.surge, strain, strain > l.surge ? 14 : 6, dt);
    l.glitch = still || calm ? 0 : Math.max(glitch, l.glitch * Math.exp(-8 * dt));
    const jolt = still ? 0 : Math.exp(-5.5 * this.#knock), shake = jolt * Math.sin(this.#knock * 36) * 0.07 * this.#fight.side;
    const crawl = (Math.sin(t * 1.9) * Math.sin(t * 0.77 + 1) > -0.3 ? 0.27 : 0.02) * (1 - 0.7 * l.surge) - 1.3 * jolt ** 3;
    if (still) this.#slip = 0;
    else if (on) this.#slip = near(wrap(this.#slip), 0, 2.6, dt);
    else if (!calm) this.#slip += (crawl * dt - spun) * (1 - Math.exp(-since * 2.2 * (this.phase === "dying" ? 1 : 9)));
    ease("sink", on ? 0 : 1, (on ? 2.1 : 3.6) * mix(1, 0.5, c));
    const thud = this.phase === "dying" && !still ? Math.exp(-since * 3) * Math.sin(since * 32) * 0.05 : 0;
    p.yaw = g.yaw + this.#slip;
    p.pitch = mix(g.pitch, 0.42 + mix(0.1, 0.03, c) * Math.sin(t * 0.53) + h.pitch, l.sink) + thud + shake;
    p.roll = mix(g.roll, 0.16 + mix(0.12, 0.03, c) * Math.sin(t * 0.37), l.sink) + thud * 0.7 - shake * 0.8;
    p.x = mix(g.x, 0.08, l.sink);
    const pose = turned(p), size = 1 + l.gap, turning = this.#layers(); // whatever it tries, its lowest corner stays in the water
    const lies = depth(pose, [0, 0, 0, 0]) * size - 0.5 + mix(0.06, 0.1, c) * Math.sin(t * 0.9) + 0.22 * l.surge - 0.1 * jolt;
    p.y = mix(g.y, Math.min(lies, depth(pose, turning) * size - 0.15) - HOVER, l.sink);
    p.z = mix(g.z, 0, l.sink);

    // The lights. While nobody knows how things are, they are low, but never red.
    ease("lit", on ? mix(1, 0.3, doubt) : 0, on ? 5 : 26);
    l.sweep = !on ? -1 : waking ? mix(-0.5, 6.2, smooth(since / (RETURN + 0.2))) : 9; // light climbs out of the water
    const breathe = 0.8 + mix(0.2, 0.1, c) * Math.sin(since * 1.5) - mix(0.2, 0, c) * Math.max(0, Math.sin(since * 7.3) * Math.sin(since * 2.9));
    ease("red", on && !waking ? 0 : 1, 5);
    ease("heat", on ? Number(waking) : breathe, on ? 2.5 : 4.5);
    ease("gap", on ? 0 : 0.075, on ? 4 : 3);
    ease("dim", on ? 0.55 * doubt : 1, on ? 0.9 : 2.2);
    ease("ambient", on ? mix(1, 0.5, doubt) : 0.36, on ? 1.6 : 5);
    // quicker during a save, frozen without power, and upwards when the light returns
    ease("rain", on ? (waking && since < 1.8 ? -1.3 : (this.phase === "saving" ? 1.7 : 1) * mix(1, 0.2, doubt) * mix(1, 0.3, c)) : 0, on ? 3.2 : 4.2);
    ease("poolLit", this.saved.index < 0 ? 0 : mix(1, 0.6, on ? doubt : 0), 2.5);
    ease("stir", this.phase === "saving" || waking ? 1 : 0, 2);
    l.flash = still ? 0 : l.flash * Math.exp(-2.6 * dt);
    if (!on) l.out = still ? 9 : l.out + dt * (0.45 + l.out);
    else if (l.back >= 0) { l.back = still ? 9 : l.back + dt * 0.42; if (l.back > 1.5) Object.assign(l, { out: -1, back: -1 }); }
    if (this.phase === "dying" && !still && since >= 0.32 && since - dt < 0.32) l.splash = 0;
    l.pulse = still ? 9 : Math.min(9, l.pulse + dt);
    l.splash = still ? 9 : Math.min(9, l.splash + dt);

    return { look: l, memory: this.#memory, kept: this.#kept, cube: this.#shape(), turn: turning, pool: this.saved.cube, pose, under: turned(g), at: p, below: g, down: swing(this.down) };
  }

  /**
   * Without power it keeps trying to find its way back. A layer starts to turn, grinds, sticks, shakes and slips.
   * Nothing here changes what the cube holds: every try ends where it began.
   */
  #struggle(dt: number) {
    const f = this.#fight, T = this.#t;
    f.t += dt;
    while (!f.now || f.t >= f.now.time) {
      f.t = f.now ? f.t - f.now.time : 0;
      if (!f.list.length) this.#plan();
      f.now = f.list.shift()!;
      if (f.now.kind === "slip") { this.#knock = 0; f.side = -f.side; }
    }
    const { kind, time, from, to, beat } = f.now, x = f.t / time;
    let angle = to, strain = 0, glitch = 0;
    if (kind === "push") { angle = mix(from, to, grind(x)); strain = x; glitch = x > 0.55 ? 0.35 : 0.05; }
    if (kind === "stick") { angle = to + 0.05 * Math.sin(T * 83) * Math.sin(T * 29) + 0.02 * Math.sin(T * 137); strain = 1; glitch = Math.sin(Math.floor(T * 15) * 12.9898) > -0.2 ? 1 : 0.25; }
    if (kind === "slip") { angle = mix(from, to, 1 - (1 - x) ** 3); strain = 1 - x; glitch = 1; }
    if (kind === "rest") angle = to + Math.exp(-9 * this.#knock) * Math.sin(this.#knock * 46) * 0.06;
    this.#jam = { beat, angle };
    return { strain, glitch };
  }

  /** Most tries are the real first turn of the way back. It never gets through. */
  #plan() {
    const r = Math.random, beat = (r() < 0.6 && undo(this.#trail)[0]) || muddle(1)[0]!, list: Move[] = [];
    let at = 0, reach = mix(0.34, 0.85, r());
    const go = (kind: Move["kind"], time: number, to: number) => { list.push({ kind, time, from: at, to, beat }); at = to; };
    go("rest", mix(0.1, 0.6, r()), 0);
    for (let n = r() < 0.45 ? 2 : 1; n; n--, reach = Math.min(1.2, reach * 1.35)) {
      go("push", mix(0.32, 0.75, r()), reach);
      go("stick", mix(0.18, 0.55, r()), reach);
      go("slip", mix(0.07, 0.13, r()), n > 1 ? reach * mix(0.15, 0.4, r()) : 0);
    }
    this.#fight.list = list;
  }

  #angle(b: Turning) {
    const x = b.at / b.time, k = b.heavy ? 1 - (1 - x) ** 2.2 : swing(x);
    return b.part ? mix(b.part[0], b.part[1], k) : k;
  }

  #layers(): number[] {
    const now = this.#beat ?? this.#jam, out = [0, 0, 0, 0];
    if (!now) return out;
    const { axis, turns } = now.beat, angle = "angle" in now ? now.angle : this.#angle(now), part = "angle" in now || now.part;
    out[0] = axis;
    for (const t of turns) out[t.layer + 2] = part ? Math.sign(t.turns) * angle : (t.turns * Math.PI * angle) / 2;
    return out;
  }

  /** 26 matrices, with the layer that is turning part of the way round. */
  #shape(): State {
    const [axis = 0, ...angles] = this.#layers();
    if (!angles.some(Boolean)) return this.cube;
    const spins = angles.map((a) => spin(axis, a));
    return this.cube.map((m, i) => { const layer = layerOf(this.cube, i, axis) + 1; return angles[layer] ? times(spins[layer]!, m) : m; });
  }
}

const turned = (p: Place): Matrix => times(times(spin(2, p.roll), spin(0, p.pitch)), spin(1, p.yaw));

/** How far the lowest corner is below the middle of the cube, with its layers turned like this. */
export const depth = (pose: Matrix, [axis = 0, ...angles]: number[]): number => Math.max(...angles.map((angle, i) => {
  const down = times(pose, spin(axis, angle)).slice(3, 6);
  return down.reduce((sum, c, k) => sum + (k === axis ? 0.47 * Math.abs(c) - (i - 1) * c : 1.46 * Math.abs(c)), 0);
}));
