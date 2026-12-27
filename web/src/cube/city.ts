/**
 * The city across the water, drawn once when the page opens. Three sheets, one per distance.
 *
 * A sheet isn't a picture yet. Each point says how bright the wall is, how much white light and how much warm light
 * it gives, and whether there is a building at all. The scene adds the colours, so the lights can go out with the power.
 *
 * Places and sizes are in the scene's own units: 0 is the middle of the page, up is up from the water.
 */
export const SPAN = 2.2, TALL = 0.275;

const PI = Math.PI;
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
const step = (a: number, b: number, x: number) => { const t = Math.min(1, Math.max(0, (x - a) / (b - a))); return t * t * (3 - 2 * t); };

type Point = [x: number, y: number];
type Edge = (y: number) => number;
type Paper = OffscreenCanvasRenderingContext2D;
/** How a building's windows are lit, and a few things that only some buildings have. */
type Look = { warm?: number; busy?: number; dim?: number; tilt?: number; rise?: number; quiet?: number; shade?: number; lit?: boolean; spire?: number; top?: number; turns?: number; turn?: number; tiers?: [wide: number, to: number][] };
export type Pixels = { width: number; height: number; data: Uint8Array };

class Sheet {
  w: number; h: number; k: number; wall: Paper; lamp: Paper; seed: number; gleam: number;
  /** `gleam` is how strongly its built-in lights show. */
  constructor(width: number, seed: number, gleam = 1) {
    this.gleam = gleam;
    this.w = width; this.h = Math.round((width / SPAN) * TALL); this.k = width / SPAN;
    const paper = () => { const c = new OffscreenCanvas(this.w, this.h).getContext("2d", { willReadFrequently: true })!; c.fillStyle = "#000"; c.fillRect(0, 0, this.w, this.h); return c; };
    this.wall = paper(); // red: how bright, green: is there a wall
    this.lamp = paper(); // red: white light, green: warm light
    this.seed = seed;
  }
  r() { this.seed = (this.seed * 16807) % 2147483647; return this.seed / 2147483647; }
  X(x: number) { return (x + SPAN / 2) * this.k; }
  Y(y: number) { return this.h - y * this.k; }

  path(c: Paper, points: Point[]) { c.beginPath(); points.forEach(([x, y], i) => (i ? c.lineTo(this.X(x), this.Y(y)) : c.moveTo(this.X(x), this.Y(y)))); }

  /** A wall, a little brighter at the top. It hides whatever stands behind it, lights included. */
  face(points: Point[], low: number, high = low) {
    const ys = points.map((p) => p[1]), g = this.wall.createLinearGradient(0, this.Y(Math.min(...ys)), 0, this.Y(Math.max(...ys)));
    g.addColorStop(0, `rgb(${low * 255} 255 0)`); g.addColorStop(1, `rgb(${high * 255} 255 0)`);
    this.path(this.wall, points); this.wall.fillStyle = g; this.wall.fill();
    this.path(this.lamp, points); this.lamp.fillStyle = "#000"; this.lamp.fill();
  }
  /** An edge that catches the glow of the world behind. */
  rim(points: Point[], strong = 0.5, wide = 1.1) {
    const c = this.wall; c.save(); c.globalCompositeOperation = "lighter";
    this.path(c, points); c.strokeStyle = `rgb(${strong * 255} 0 0)`; c.lineWidth = wide * (this.k / 1862); c.stroke(); c.restore();
  }
  /** A line of light built into the walls. */
  line(points: Point[], white: number, warm = 0, wide = 1.3) {
    white *= this.gleam; warm *= this.gleam;
    const c = this.lamp; c.save(); c.globalCompositeOperation = "lighter";
    this.path(c, points); c.strokeStyle = `rgb(${white * 255} ${warm * 255} 0)`; c.lineWidth = wide * (this.k / 1862); c.stroke(); c.restore();
  }
  halo(x: number, y: number, size: number, white: number, warm = 0) {
    white *= this.gleam; warm *= this.gleam;
    const c = this.lamp, X = this.X(x), Y = this.Y(y), s = size * this.k, g = c.createRadialGradient(X, Y, 0, X, Y, s);
    g.addColorStop(0, `rgb(${white * 255} ${warm * 255} 0)`); g.addColorStop(0.35, `rgb(${white * 80} ${warm * 80} 0)`); g.addColorStop(1, "rgb(0 0 0)");
    c.save(); c.globalCompositeOperation = "lighter"; c.fillStyle = g; c.fillRect(X - s, Y - s, 2 * s, 2 * s); c.restore();
  }

  /**
   * Lit floors between two edges. Light comes in long strips, as offices are lit a room or a whole floor at a time,
   * and never as a grid of dots.
   */
  floors(left: Edge, right: Edge, from: number, to: number, { warm = 0.6, busy = 0.4, dim = 1, tilt = 0, rise = 0.00235, quiet = 17 }: Look = {}) {
    const c = this.lamp, thick = Math.max(1, rise * this.k * 0.42), skip = Math.floor(this.r() * quiet);
    c.save(); c.globalCompositeOperation = "lighter";
    let n = 0;
    for (let y = from + rise; y < to - rise * 0.6; y += rise, n++) {
      if ((n + skip) % quiet < 1) continue; // machines live on these floors
      const a = left(y) + 0.0011, b = right(y) - 0.0011, wide = b - a;
      if (wide <= 0.0008) continue;
      const mood = busy * mix(0.25, 1.6, this.r()) * mix(1.15, 0.8, (y - from) / (to - from));
      for (let x = a; x < b;) {
        const run = Math.min(b - x, wide * mix(0.06, 0.5, this.r() ** 2) + 0.0009);
        if (this.r() < mood) {
          const k = dim * mix(0.16, 0.72, this.r() ** 1.7), cosy = this.r() < warm;
          c.fillStyle = cosy ? `rgb(${k * 40} ${k * 255} 0)` : `rgb(${k * 235} ${k * 40} 0)`;
          c.fillRect(this.X(x), this.Y(y + tilt * (x - a)) - thick / 2, Math.max(0.6, (run - 0.0004) * this.k), thick);
        }
        x += run + 0.0005;
      }
    }
    c.restore();
  }

  /** What the two sides of a building at this place have in common: which one we see, and how much of it. */
  view(x: number, w: number) { const s = x < 0 ? 1 : -1; return { s, d: s * w * 0.34 * Math.min(1, Math.abs(x) / 0.42), drop: 0.965 }; }

  /** One straight block, seen a little from the side. */
  block(x: number, w: number, y0: number, y1: number, o: Look = {}) {
    const { s, d, drop } = this.view(x, w), a = x - w / 2, b = x + w / 2, near = s > 0 ? b : a, top = mix(y0, y1, drop);
    const front = o.shade ?? 0.3;
    this.face([[near, y0], [near + d, y0], [near + d, top], [near, y1]], front * 0.36, front * 0.62);
    this.face([[a, y0], [b, y0], [b, y1], [a, y1]], front * 0.62, front);
    this.rim([[a, y1], [b, y1]], 0.34); this.rim([[near, y1], [near + d, top]], 0.28);
    const outer = s > 0 ? a : b;
    this.rim([[outer, y0], [outer, y1]], 0.22);
    if (o.lit !== false) {
      this.floors(() => a, () => b, y0, y1, o);
      if (Math.abs(d) > 0.002) this.floors(() => Math.min(near, near + d), () => Math.max(near, near + d), y0, y1 * 0.985, { ...o, dim: (o.dim ?? 1) * 0.5 });
    }
    return { a, b, near, d, top };
  }
  spire(x: number, y0: number, y1: number, strobe = true) {
    this.face([[x - 0.0011, y0], [x + 0.0011, y0], [x + 0.00025, y1], [x - 0.00025, y1]], 0.4, 0.75);
    if (strobe) this.halo(x, y1, 0.0026, 0.7);
  }

  /* ---- the buildings ---- */

  setback(x: number, w: number, h: number, o: Look = {}) {
    const tiers = o.tiers ?? [[1, 0.46], [0.76, 0.72], [0.52, 0.9], [0.28, 1]];
    let from = 0;
    for (const [k, to] of tiers) { const t = this.block(x, w * k, from * h, to * h, o); this.line([[t.a, to * h], [t.b, to * h]], 0.32, 0.12); from = to; }
    if (o.spire) this.spire(x, h, h * (1 + o.spire));
  }
  taper(x: number, w: number, h: number, o: Look = {}) {
    const { s, d } = this.view(x, w), top = o.top ?? 0.42, L = (y: number) => x - (w / 2) * mix(1, top, (y / h) ** 1.25), R = (y: number) => x + (w / 2) * mix(1, top, (y / h) ** 1.25);
    const n = 14, up = Array.from({ length: n + 1 }, (_, i) => (h * i) / n), near = s > 0 ? R : L, far = (y: number) => near(y) + d * mix(1, top, y / h);
    this.face([...up.map((y): Point => [near(y), y]), ...[...up].reverse().map((y): Point => [far(y), y * 0.972])], 0.1, 0.17);
    this.face([...up.map((y): Point => [L(y), y]), ...[...up].reverse().map((y): Point => [R(y), y])], 0.17, 0.32);
    this.floors(L, R, 0, h * 0.94, { warm: 0.3, busy: 0.34, ...o });
    this.rim(up.map((y): Point => [s > 0 ? L(y) : R(y), y]), 0.34);
    this.line(up.map((y): Point => [near(y), y]), 0.5, 0, 1.2);                       // one long line of light up the corner
    this.line([[L(h), h], [R(h), h]], 0.95, 0, 2); this.halo(x, h, w * 0.5, 0.26); // and a crown
    if (o.spire) this.spire(x, h, h * (1 + o.spire));
  }
  /** One straight edge and one that swells like a sail. */
  sail(x: number, w: number, h: number, o: Look = {}) {
    const s = o.turn ?? (x < 0 ? 1 : -1), back = x - (s * w) / 2, belly = (y: number) => back + s * w * Math.cos((y / h) ** 1.35 * PI * 0.5) ** 0.72;
    const n = 60, up = Array.from({ length: n + 1 }, (_, i) => h * (1 - (1 - i / n) ** 2)), a = (y: number) => Math.min(back, belly(y)), b = (y: number) => Math.max(back, belly(y));
    this.face([...up.map((y): Point => [back, y]), ...[...up].reverse().map((y): Point => [belly(y), y])], 0.16, 0.36);
    this.floors(a, b, 0, h * 0.93, { warm: 0.18, busy: 0.42, ...o });
    this.line(up.map((y): Point => [belly(y), y]), 0.62, 0, 1.5);
    this.rim([[back, 0], [back, h]], 0.4);
    this.spire(back, h * 0.97, h * 1.16);
  }
  /** Floors that turn a little further with every storey. */
  twist(x: number, w: number, h: number, o: Look = {}) {
    const turn = o.turns ?? 1.15, W = (y: number) => (w / 2) * mix(1, 0.72, y / h), e = (y: number, p: number) => x + W(y) * Math.cos((y / h) * PI * turn + p) * 1.02;
    const n = 40, up = Array.from({ length: n + 1 }, (_, i) => (h * i) / n), four = [0, PI / 2, PI, PI * 1.5];
    const L = (y: number) => Math.min(...four.map((p) => e(y, p))), R = (y: number) => Math.max(...four.map((p) => e(y, p)));
    this.face([...up.map((y): Point => [L(y), y]), ...[...up].reverse().map((y): Point => [R(y), y])], 0.14, 0.3);
    this.floors(L, R, 0, h * 0.97, { warm: 0.35, busy: 0.36, ...o });
    for (const p of four) { // only the edges on our side of the building
      let run: Point[] = [];
      for (const y of up) { if (Math.sin((y / h) * PI * turn + p) > -0.02) run.push([e(y, p), y]); else { if (run.length > 1) this.line(run, 0.46, 0, 1.2); run = []; } }
      if (run.length > 1) this.line(run, 0.46, 0, 1.2);
    }
    this.line([[L(h), h], [R(h), h]], 0.7, 0, 1.6); this.halo(x, h, w * 0.42, 0.2);
  }
  round(x: number, w: number, h: number, o: Look = {}) {
    const a = x - w / 2, b = x + w / 2, cap = w * 0.34, n = 12, dome = Array.from({ length: n + 1 }, (_, i): Point => { const t = (PI * i) / n; return [x + (w / 2) * Math.cos(t), h - cap + cap * Math.sin(t)]; });
    this.face([[a, 0], [b, 0], ...dome], 0.13, 0.28);
    const g = this.wall.createLinearGradient(this.X(a), 0, this.X(b), 0); // round, so it darkens towards both sides
    this.wall.save(); this.wall.globalCompositeOperation = "lighter"; g.addColorStop(0, "rgb(0 0 0)"); g.addColorStop(x < 0 ? 0.3 : 0.7, "rgb(34 0 0)"); g.addColorStop(1, "rgb(0 0 0)");
    this.wall.fillStyle = g; this.wall.fillRect(this.X(a), this.Y(h - cap), w * this.k, (h - cap) * this.k); this.wall.restore();
    this.floors(() => a, () => b, 0, h - cap, { warm: 0.55, busy: 0.5, ...o });
    for (let y = h * 0.22; y < h - cap; y += h * 0.19) this.line([[a, y], [b, y]], 0.42, 0.1, 1.5);
    this.rim(dome, 0.45); this.line(dome, 0.35, 0, 1.2);
  }
  /** Three towers that carry one long garden. */
  gate(x: number, w: number, h: number, o: Look = {}) {
    for (const k of [-0.36, 0, 0.36]) this.block(x + w * k, w * 0.17, 0, h, { warm: 0.72, busy: 0.52, ...o });
    const a = x - w * 0.56, b = x + w * 0.52, y = h, t = h * 0.075;
    this.face([[a, y + t * 0.55], [x - w * 0.42, y], [b, y], [b + w * 0.02, y + t], [a + w * 0.03, y + t]], 0.3, 0.42);
    this.line([[x - w * 0.42, y], [b, y]], 0.25, 0.8, 1.6); this.line([[a + w * 0.03, y + t], [b + w * 0.02, y + t]], 0.75, 0.1, 1.2);
    this.halo(x, y + t, w * 0.3, 0.1, 0.12);
  }
  dome(x: number, w: number, h: number) {
    const n = 22, arc = Array.from({ length: n + 1 }, (_, i): Point => { const t = (PI * i) / n; return [x + (w / 2) * Math.cos(t), h * Math.sin(t) ** 0.86]; });
    this.face([...arc], 0.12, 0.26); this.rim(arc, 0.4);
    for (const k of [0.36, 0.7]) this.line(arc.map(([px, py]): Point => [x + (px - x) * k, py]), 0.16, 0.1, 1);
    for (const k of [0.3, 0.62]) { const half = (w / 2) * Math.sqrt(1 - k ** 2.3); this.line([[x - half, h * k], [x + half, h * k]], 0.12, 0.28, 1); }
    this.halo(x, h * 0.2, w * 0.42, 0.05, 0.3);
  }
  orb(x: number, w: number, h: number) {
    this.face([[x - w * 0.10, 0], [x + w * 0.10, 0], [x + w * 0.035, h * 0.86], [x - w * 0.035, h * 0.86]], 0.2, 0.4);
    this.face([[x - w * 0.4, 0], [x - w * 0.28, 0], [x - w * 0.02, h * 0.34], [x - w * 0.09, h * 0.34]], 0.14, 0.25); this.face([[x + w * 0.4, 0], [x + w * 0.28, 0], [x + w * 0.02, h * 0.34], [x + w * 0.09, h * 0.34]], 0.14, 0.25);
    for (const [at, r] of [[0.36, 0.25], [0.72, 0.15]] as const) {
      const ring = Array.from({ length: 25 }, (_, i): Point => [x + w * r * Math.cos((PI * i) / 12), h * at + w * r * Math.sin((PI * i) / 12)]);
      this.face(ring, 0.16, 0.42); this.rim(ring, 0.3);
      for (const k of [-0.35, 0, 0.35]) { const half = w * r * Math.sqrt(1 - k * k); this.line([[x - half, h * at + w * r * k], [x + half, h * at + w * r * k]], k ? 0.2 : 0.5, k ? 0.4 : 0.25, 1.3); }
    }
    this.spire(x, h * 0.85, h);
  }
  /** Diamonds of steel all the way up. */
  net(x: number, w: number, h: number, o: Look = {}) {
    const L = (y: number) => x - (w / 2) * mix(1, 0.7, (y / h) ** 2), R = (y: number) => x + (w / 2) * mix(1, 0.7, (y / h) ** 2), n = 9;
    this.face([[L(0), 0], [R(0), 0], [R(h * 0.5), h * 0.5], [R(h), h], [L(h), h], [L(h * 0.5), h * 0.5]], 0.15, 0.3);
    this.floors(L, R, 0, h, { warm: 0.6, busy: 0.22, ...o });
    for (let i = 0; i < n; i++) { const y0 = (h * i) / n, y1 = (h * (i + 1)) / n; this.line([[L(y0), y0], [R(y1), y1]], 0.27, 0, 1); this.line([[R(y0), y0], [L(y1), y1]], 0.27, 0, 1); }
    this.rim([[L(0), 0], [L(h * 0.5), h * 0.5], [L(h), h], [R(h), h]], 0.36); this.line([[L(h), h], [R(h), h]], 0.6, 0, 1.6);
  }
  wedge(x: number, w: number, h: number, o: Look = {}) {
    const s = x < 0 ? 1 : -1, a = x - w / 2, b = x + w / 2, hi = (px: number) => h * mix(0.8, 1, s > 0 ? (b - px) / w : (px - a) / w);
    this.block(x, w, 0, h * 0.8, o);
    this.face([[a, h * 0.8], [b, h * 0.8], [b, hi(b)], [a, hi(a)]], 0.3, 0.4);
    this.line([[a, hi(a)], [b, hi(b)]], 0.8, 0, 1.6); this.rim([[a, hi(a)], [b, hi(b)]], 0.4);
  }

  pixels(): Pixels {
    const a = this.wall.getImageData(0, 0, this.w, this.h).data, b = this.lamp.getImageData(0, 0, this.w, this.h).data, out = new Uint8Array(a.length);
    for (let i = 0; i < a.length; i += 4) { out[i] = a[i]; out[i + 1] = b[i]; out[i + 2] = b[i + 1]; out[i + 3] = a[i + 1]; }
    return { width: this.w, height: this.h, data: out };
  }
}

/** Row upon row of ordinary buildings. They stay low in the middle, where the cube is. */
type Row = Look & { from: number; to: number; gap: number; thin: number; wide: number; low: number; high: number; valley: number };
function rows(sheet: Sheet, { from, to, gap, thin, wide, low, high, valley, ...o }: Row) {
  for (let x = from; x < to;) {
    const w = mix(thin, wide, sheet.r() ** 1.5), open = mix(valley, 1, step(0.10, 0.46, Math.abs(x))), h = open * mix(low, high, sheet.r() ** 2.1), pick = sheet.r();
    const look = { ...o, warm: sheet.r() < 0.55 ? 0.8 : 0.15, busy: (o.busy ?? 0.35) * mix(0.5, 1.35, sheet.r()), shade: (o.shade ?? 0.3) * mix(0.75, 1.2, sheet.r()) };
    if (pick < 0.13) sheet.setback(x, w * 1.2, h * 1.15, { ...look, tiers: [[1, 0.6], [0.68, 0.86], [0.36, 1]], spire: sheet.r() < 0.4 ? 0.22 : 0 });
    else if (pick < 0.2) sheet.round(x, w * 0.9, h, look);
    else if (pick < 0.27) sheet.wedge(x, w, h, look);
    else if (pick < 0.32) sheet.taper(x, w, h * 1.2, { ...look, spire: 0.16 });
    else sheet.block(x, w, 0, h, look);
    x += w * mix(0.72, 1.25, sheet.r()) + gap * sheet.r();
  }
}

/**
 * The far, the middle and the near sheet. Each is drawn when you ask for it, because all at once would hold up the page.
 * `size` is the width of a sheet in pixels: 4096, or half of that on a phone.
 */
export const city = (size = 4096): (() => Pixels)[] => [
  () => {
    const far = new Sheet(size, 4711, 0.3);
    rows(far, { from: -1.09, to: 1.09, gap: 0.006, thin: 0.008, wide: 0.022, low: 0.014, high: 0.088, valley: 0.62, busy: 0.2, dim: 0.62, shade: 0.34 });
    return far.pixels();
  },
  () => {
    const mid = new Sheet(size, 90210, 0.45);
    rows(mid, { from: -1.09, to: 1.09, gap: 0.016, thin: 0.013, wide: 0.034, low: 0.012, high: 0.094, valley: 0.36, busy: 0.34, dim: 0.85, shade: 0.3 });
    return mid.pixels();
  },
  () => {
    const near = new Sheet(size, 1337);
    rows(near, { from: -1.09, to: 1.09, gap: 0.05, thin: 0.02, wide: 0.05, low: 0.007, high: 0.024, valley: 0.8, busy: 0.5, dim: 0.9, shade: 0.24 });
    // The buildings you would recognise the city by.
    near.round(-0.985, 0.03, 0.1); near.taper(-0.90, 0.036, 0.15, { spire: 0.24 }); near.setback(-0.82, 0.05, 0.095);
    near.sail(-0.735, 0.05, 0.118); near.taper(-0.632, 0.038, 0.166, { spire: 0.27 }); near.wedge(-0.575, 0.032, 0.088, { warm: 0.75 });
    near.gate(-0.485, 0.098, 0.079); near.round(-0.398, 0.027, 0.104, { warm: 0.3 }); near.setback(-0.342, 0.043, 0.082, { spire: 0.3 });
    near.orb(-0.268, 0.062, 0.126); near.net(-0.205, 0.026, 0.064); near.dome(-0.142, 0.07, 0.024);
    near.dome(0.085, 0.046, 0.017); near.block(0.142, 0.022, 0, 0.044, { warm: 0.8, busy: 0.5 }); near.net(0.196, 0.03, 0.078);
    near.twist(0.268, 0.031, 0.124); near.setback(0.335, 0.054, 0.088, { warm: 0.8 }); near.taper(0.418, 0.038, 0.154, { top: 0.3, spire: 0.34 });
    near.round(0.478, 0.026, 0.084); near.sail(0.548, 0.052, 0.128); near.dome(0.618, 0.082, 0.032); near.wedge(0.678, 0.034, 0.096, { warm: 0.2 });
    near.twist(0.742, 0.034, 0.138, { turns: 0.9 }); near.gate(0.84, 0.09, 0.07); near.taper(0.935, 0.034, 0.142, { spire: 0.2 }); near.net(1.0, 0.036, 0.09);

    // Lamps along the water.
    for (let x = -1.09; x < 1.09; x += 0.0042 + near.r() * 0.006) near.halo(x, 0.0016, 0.0024, 0.1, 0.25 + near.r() * 0.5);
    return near.pixels();
  },
];
