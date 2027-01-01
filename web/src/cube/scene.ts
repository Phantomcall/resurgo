/** Draws one frame at a time: the pool's picture, then the world, the cube and the rain, then the glow. */
import { city, SPAN } from "./city.ts";
import { HOMES, type Matrix, type State } from "./cube.ts";
import { type Frame, HOVER } from "./director.ts";
import * as glsl from "./shaders.ts";

const GLYPHS = [..."アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン0123456789ガギグゴザジズ"];

/**
 * Three deep colours, two sides each: astral blue on R and U, amethyst on L and F, the teal of the nebula on D and B. The
 * night itself and the light at the planet's edge are a darker blue and a lighter teal. By day blue becomes the windows,
 * amethyst stays, and teal becomes ink. Of all ways to share out three colours, this one shows the most of every
 * formation. Listed as R L U D F B. Red only ever means "no power".
 */
type Tone = [colour: string, strength: number];
const ASTRAL: Tone = ["#0b3772", 1], NEBULA: Tone = ["#174b5b", 1], NIGHT: Tone = ["#111b49", 1], EDGE: Tone = ["#3d7c84", 0.62], AMETHYST: Tone = ["#331463", 0.85];
export const TONES = [ASTRAL, AMETHYST, NIGHT, EDGE, AMETHYST, NEBULA];

const FAR = 11, EYE = 0.6; // from the camera to the cube, and how high the camera is above the water
const PIECES = HOMES.length;

const linear = (hex: string, k: number) => [1, 3, 5].map((i) => { const c = parseInt(hex.slice(i, i + 2), 16) / 255; return k * (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4); });

/** A box with soft edges. Every side covers its own half of each edge. The points in between let its skin move by day. */
function piece(half = 0.488, round = 0.07, steps = 3, between = 6) {
  const flat = half - round, line: number[] = [];
  for (let i = steps; i >= 0; i--) line.push(-flat - round * Math.tan((Math.PI / 4) * (i / steps)));
  for (let i = 1; i <= between; i++) line.push(-flat + (2 * flat * i) / (between + 1));
  for (let i = 0; i <= steps; i++) line.push(flat + round * Math.tan((Math.PI / 4) * (i / steps)));
  const sides = [[[1, 0, 0], [0, 0, -1], [0, 1, 0]], [[-1, 0, 0], [0, 0, 1], [0, 1, 0]], [[0, 1, 0], [1, 0, 0], [0, 0, -1]], [[0, -1, 0], [1, 0, 0], [0, 0, 1]], [[0, 0, 1], [1, 0, 0], [0, 1, 0]], [[0, 0, -1], [-1, 0, 0], [0, 1, 0]]];
  const data: number[] = [], index: number[] = [], n = line.length;
  sides.forEach(([out, u, v], side) => {
    const base = data.length / 7;
    for (const b of line) for (const a of line) {
      const p = [0, 1, 2].map((k) => out![k]! * half + u![k]! * a + v![k]! * b), inner = p.map((c) => Math.max(-flat, Math.min(flat, c)));
      const d = p.map((c, k) => c - inner[k]!), l = Math.hypot(...d);
      data.push(...inner.map((c, k) => c + (d[k]! / l) * round), ...d.map((c) => c / l), side);
    }
    for (let j = 0; j < n - 1; j++) for (let i = 0; i < n - 1; i++) { const o = base + j * n + i; index.push(o, o + 1, o + n, o + 1, o + n + 1, o + n); }
  });
  return { data: new Float32Array(data), index: new Uint16Array(index) };
}

/** The cities on the planet, seen from orbit: streets, squares and the glow over them. A tile that repeats. */
function streets(size = 1024) {
  const c = new OffscreenCanvas(size, size), x = c.getContext("2d")!;
  let seed = 7;
  const r = () => { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };
  const everywhere = (draw: () => void) => { for (const dx of [-size, 0, size]) for (const dy of [-size, 0, size]) { x.save(); x.translate(dx, dy); draw(); x.restore(); } };
  x.fillStyle = "#000"; x.fillRect(0, 0, size, size);
  x.globalCompositeOperation = "lighter";
  const hubs = Array.from({ length: 34 }, (): [number, number, number] => [Math.floor(r() * 64) * 16, Math.floor(r() * 64) * 16, 0.35 + r() ** 2 * 0.9]);
  everywhere(() => { for (const [a, b, k] of hubs) { const g = x.createRadialGradient(a, b, 0, a, b, 90 * k + 26); g.addColorStop(0, `rgb(0 0 ${Math.round(190 * k)})`); g.addColorStop(1, "rgb(0 0 0)"); x.fillStyle = g; x.fillRect(a - 170, b - 170, 340, 340); } });
  // streets run straight or at 45 degrees, like tracks on a circuit board
  const ways = [[1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0], [-1, -1], [0, -1], [1, -1]] as const, tracks: [path: [number, number][], bright: number, wide: number][] = [];
  for (let i = 0; i < 230; i++) {
    let [a, b] = i < 150 ? hubs[i % hubs.length]! : [Math.floor(r() * 64) * 16, Math.floor(r() * 64) * 16] as const, w = Math.floor(r() * 8);
    const path: [number, number][] = [[a, b]];
    for (let n = 3 + Math.floor(r() * 7); n--;) { const l = (1 + Math.floor(r() * 5)) * 16; a += ways[w]![0] * l; b += ways[w]![1] * l; path.push([a, b]); w = (w + (r() < 0.5 ? 1 : 7)) % 8; }
    tracks.push([path, 0.35 + r() * 0.65, r() < 0.14 ? 2.4 : 1.25]);
  }
  everywhere(() => { for (const [path, k, w] of tracks) { x.strokeStyle = `rgb(0 ${Math.round(210 * k)} 0)`; x.lineWidth = w; x.beginPath(); path.forEach(([a, b], n) => (n ? x.lineTo(a, b) : x.moveTo(a, b))); x.stroke(); } });
  const lamps: [number, number, number, number][] = [];
  for (const [a, b, k] of hubs) for (let n = 0; n < 150 * k; n++) { const d = r() ** 1.7 * 86 * k + 3, t = r() * 6.283; lamps.push([Math.round((a + Math.cos(t) * d) / 4) * 4, Math.round((b + Math.sin(t) * d) / 4) * 4, 1.2 + r() * 1.7, 0.4 + r() * 0.6]); }
  for (const [path] of tracks) for (const [a, b] of path) if (r() < 0.7) lamps.push([a - 1.5, b - 1.5, 3, 0.5 + r() * 0.5]);
  everywhere(() => { for (const [a, b, s, k] of lamps) { x.fillStyle = `rgb(${Math.round(255 * k)} 0 0)`; x.fillRect(a, b, s, s); } });
  return c;
}

type Pass = "noise" | "bend" | "world" | "cube" | "strand" | "rain" | "down" | "up" | "finish";
type Program = { p: WebGLProgram; u: (name: string) => WebGLUniformLocation | null };
type Target = { fbo: WebGLFramebuffer; w: number; h: number; buffers: WebGLRenderbuffer[]; tex?: WebGLTexture };
type Solid = { vao: WebGLVertexArrayObject; turns: WebGLBuffer };
type Place = { x: number; y: number; z: number };
type Wrap = "REPEAT" | "MIRRORED_REPEAT" | "CLAMP_TO_EDGE";
type Cube = { state: State; pose: Matrix; at: Place; mirror: boolean; uFade?: number } & Record<"uGap" | "uMem" | "uLit" | "uRed" | "uHeat" | "uFlash" | "uSweep" | "uAmbient" | "uSurge" | "uGlitch", number>;

const FEWEST = 5e5, TOO_SLOW = 21, FRAMES = 45; // pixels, milliseconds, and how many frames to judge by

export class Scene {
  width = 0; height = 0;
  /** On a small screen the cube has the top of the page to itself, and the words come after it, over the water. This is how high that part is, in CSS pixels. Elsewhere it is 0. */
  strip = 0;
  /** How far the picture has moved up with the page, in CSS pixels. */
  lift = 0;
  /** Label boxes in CSS pixels, so the picture stays dark behind the words: x, y, width, height. */
  shade: [x: number, y: number, width: number, height: number][] = [];
  /** The light mode. It spreads out from the cube, and is swallowed by it again. */
  light = false;
  /** Where the pointer is, in CSS pixels, and when it got there. By day, something in the cube follows it. */
  gaze: { x: number; y: number; at: number } | null = null;
  #gl: WebGL2RenderingContext; #canvas: HTMLCanvasElement; #light: number;
  #programs = {} as Record<Pass, Program>; #background: { COMPLETION_STATUS_KHR: number } | null;
  #targets: Target[] = []; #wet: Target | null = null; #sharp: Target | null = null; #warp: Target | null = null;
  #textures = {} as Record<"glyphs" | "city" | "noise" | "farTown" | "midTown" | "nearTown", WebGLTexture>;
  #solid = {} as Record<"cube" | "pool", Solid>; #blank: WebGLVertexArrayObject;
  #count = 0; #sheet = 4096; #time = 40; #fall = 0; #splash = 0;
  #lens = { x: 0.5, horizon: 0.44, zoom: 0.9 }; #cam = { x: 0, y: EYE, z: FAR }; #edge = 200;
  #dawn: number | null = null; #eye = { x: 0, y: 0, lid: 1, blink: 3 }; #drawn = 0;
  #pace: { most: number; frames: number; total: number; before: { most: number; ms: number } | null; settled: boolean };

  /** The first time, this takes a few seconds. The browser does most of it in the background, and the page keeps working. */
  static async open(canvas: HTMLCanvasElement, stop: AbortSignal): Promise<Scene> {
    const scene = new Scene(canvas), gl = scene.#gl, pause = async () => { await new Promise((go) => setTimeout(go, 10)); stop.throwIfAborted(); };
    // Asking how it goes makes the page wait for the graphics chip. So first wait until everything has reached it, and then ask about one at a time.
    const sent = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
    gl.flush();
    do await pause(); while (sent && !gl.isContextLost() && gl.getSyncParameter(sent, gl.SYNC_STATUS) !== gl.SIGNALED);
    for (const [name, { p }] of Object.entries(scene.#programs)) {
      while (scene.#background && !gl.getProgramParameter(p, scene.#background.COMPLETION_STATUS_KHR)) await pause();
      if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(`${name}: ${[...(gl.getAttachedShaders(p) ?? []).map((s) => gl.getShaderInfoLog(s)), gl.getProgramInfoLog(p)].join(" ")}`);
      await pause();
    }
    for (const step of [() => scene.#solids(), ...scene.#prints()]) { step(); await pause(); }
    return scene;
  }

  private constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "high-performance" });
    // Some phones can only draw bright light in the wider of the two formats.
    const slim = gl?.getExtension("EXT_color_buffer_float");
    if (!gl || (!slim && !gl.getExtension("EXT_color_buffer_half_float"))) throw new Error("This browser can’t draw the scene.");
    this.#gl = gl; this.#canvas = canvas; this.#light = slim ? gl.R11F_G11F_B10F : gl.RGBA16F;
    this.#background = gl.getExtension("KHR_parallel_shader_compile");
    this.#pace = { most: matchMedia("(pointer: coarse)").matches ? 1.1e6 : 2.1e6, frames: 0, total: 0, before: null, settled: false };
    const { quad } = glsl;
    for (const [name, v, f] of [["noise", quad, glsl.noise], ["bend", quad, glsl.bend], ["world", quad, glsl.world], ["cube", glsl.cubeV, glsl.cubeF], ["strand", glsl.strandV, glsl.strandF], ["rain", glsl.rainV, glsl.rainF], ["down", quad, glsl.down], ["up", quad, glsl.up], ["finish", quad, glsl.finish]] as const) this.#programs[name] = this.#build(v, f);
    this.#blank = gl.createVertexArray();
  }

  #solids() {
    const gl = this.#gl;
    const mesh = piece(), points = this.#buffer(gl.ARRAY_BUFFER, mesh.data, gl.STATIC_DRAW), homes = this.#buffer(gl.ARRAY_BUFFER, new Float32Array(HOMES.flat()), gl.STATIC_DRAW);
    this.#count = mesh.index.length;
    for (const name of ["cube", "pool"] as const) {
      const vao = gl.createVertexArray(), turns = gl.createBuffer();
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, points);
      for (const [at, n, from] of [[0, 3, 0], [1, 3, 12], [2, 1, 24]] as const) { gl.enableVertexAttribArray(at); gl.vertexAttribPointer(at, n, gl.FLOAT, false, 28, from); }
      gl.bindBuffer(gl.ARRAY_BUFFER, homes);
      gl.enableVertexAttribArray(3); gl.vertexAttribPointer(3, 3, gl.FLOAT, false, 0, 0); gl.vertexAttribDivisor(3, 1);
      gl.bindBuffer(gl.ARRAY_BUFFER, turns); gl.bufferData(gl.ARRAY_BUFFER, PIECES * 36, gl.DYNAMIC_DRAW);
      for (let k = 0; k < 3; k++) { gl.enableVertexAttribArray(4 + k); gl.vertexAttribPointer(4 + k, 3, gl.FLOAT, false, 36, k * 12); gl.vertexAttribDivisor(4 + k, 1); }
      this.#buffer(gl.ELEMENT_ARRAY_BUFFER, mesh.index, gl.STATIC_DRAW);
      this.#solid[name] = { vao, turns };
    }
    gl.bindVertexArray(null);
  }

  #buffer(kind: number, data: Float32Array<ArrayBuffer> | Uint16Array<ArrayBuffer>, use: number) { const gl = this.#gl, b = gl.createBuffer(); gl.bindBuffer(kind, b); gl.bufferData(kind, data, use); return b; }

  /** Only starts it. `open` waits until all are ready, and then looks for mistakes. */
  #build(vertex: string, fragment: string): Program {
    const gl = this.#gl, p = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]] as const) {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, source); gl.compileShader(s);
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    const seen = new Map<string, WebGLUniformLocation | null>();
    return { p, u: (n) => { if (!seen.has(n)) seen.set(n, gl.getUniformLocation(p, n)); return seen.get(n)!; } };
  }

  #texture(set: () => void, { wrap = "REPEAT", mips = true, down = wrap }: { wrap?: Wrap; mips?: boolean; down?: Wrap } = {}) {
    const gl = this.#gl, t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t); set();
    if (mips) gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, mips ? gl.LINEAR_MIPMAP_LINEAR : gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl[wrap]); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl[down]);
    return t;
  }

  /** Things that are drawn once and then only looked up: the characters, the cities and the clouds. */
  #prints() {
    const gl = this.#gl, size = Math.min(gl.getParameter(gl.MAX_TEXTURE_SIZE), matchMedia("(pointer: coarse)").matches ? 2048 : 4096), sheets = city(size), names = ["farTown", "midTown", "nearTown"] as const;
    this.#sheet = size;
    return [
      () => this.#characters(),
      () => { this.#textures.city = this.#texture(() => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, streets())); },
      ...names.map((name, i) => () => { const s = sheets[i]!(); this.#textures[name] = this.#texture(() => gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, s.width, s.height, 0, gl.RGBA, gl.UNSIGNED_BYTE, s.data), { wrap: "MIRRORED_REPEAT", down: "CLAMP_TO_EDGE" }); }),
      () => this.#clouds(),
    ];
  }
  #characters() {
    const gl = this.#gl, c = new OffscreenCanvas(512, 512), x = c.getContext("2d")!;
    x.fillStyle = "#000"; x.fillRect(0, 0, 512, 512);
    x.fillStyle = "#fff"; x.font = '700 54px "Characters"'; x.textAlign = "center"; x.textBaseline = "middle";
    for (let i = 0; i < 64; i++) { x.save(); x.translate((i % 8) * 64 + 32, Math.floor(i / 8) * 64 + 34); x.scale(-1, 1); x.fillText(GLYPHS[i % GLYPHS.length]!, 0, 0); x.restore(); }
    this.#textures.glyphs = this.#texture(() => gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, c));
  }
  #clouds() {
    const gl = this.#gl;
    this.#textures.noise = this.#texture(() => gl.texStorage2D(gl.TEXTURE_2D, 10, gl.RGBA16F, 512, 512), { mips: false });
    const fbo = gl.createFramebuffer(), { p, u } = this.#programs.noise;
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, this.#textures.noise, 0);
    gl.viewport(0, 0, 512, 512); gl.useProgram(p); gl.uniform2f(u("uRes"), 512, 512);
    gl.bindVertexArray(this.#blank); gl.drawArrays(gl.TRIANGLES, 0, 3);
    gl.bindFramebuffer(gl.FRAMEBUFFER, null); gl.deleteFramebuffer(fbo);
    gl.bindTexture(gl.TEXTURE_2D, this.#textures.noise); gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
  }

  resize(width: number, height: number) {
    if (!width || !height) return;
    this.width = width; this.height = height;
    const gl = this.#gl, scale = Math.min(devicePixelRatio, 2, Math.sqrt(this.#pace.most / (width * height)));
    const w = Math.max(1, Math.round(width * scale)), h = Math.max(1, Math.round(height * scale));
    if (this.#canvas.width === w && this.#canvas.height === h && this.#targets.length) return;
    this.#canvas.width = w; this.#canvas.height = h;
    for (const t of [...this.#targets, this.#wet, this.#sharp, this.#warp]) if (t) { gl.deleteFramebuffer(t.fbo); if (t.tex) gl.deleteTexture(t.tex); for (const b of t.buffers) gl.deleteRenderbuffer(b); }
    const target = (tw: number, th: number, format: number, depth: boolean): Target => {
      const fbo = gl.createFramebuffer(), tex = this.#texture(() => gl.texStorage2D(gl.TEXTURE_2D, 1, format, tw, th), { wrap: "CLAMP_TO_EDGE", mips: false }), buffers: WebGLRenderbuffer[] = [];
      gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
      if (depth) { const b = gl.createRenderbuffer(); gl.bindRenderbuffer(gl.RENDERBUFFER, b); gl.renderbufferStorage(gl.RENDERBUFFER, gl.DEPTH_COMPONENT24, tw, th); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, gl.DEPTH_ATTACHMENT, gl.RENDERBUFFER, b); buffers.push(b); }
      return { tex, fbo, w: tw, h: th, buffers };
    };
    const size = (n: number, i: number) => Math.max(1, n >> i);
    this.#targets = Array.from({ length: 6 }, (_, i) => target(size(w, i), size(h, i), this.#light, false));
    this.#wet = target(Math.ceil(w * 0.7), Math.ceil(h * 0.7), gl.RGBA16F, true);
    this.#warp = target(Math.ceil(w / 2), Math.ceil(h / 2), gl.RGBA16F, false);
    // Edges are smoothed here, so a turning layer stays crisp.
    const samples = Math.min(4, gl.getInternalformatParameter(gl.RENDERBUFFER, this.#light, gl.SAMPLES)?.[0] ?? 0), fbo = gl.createFramebuffer();
    gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
    const buffers = [[this.#light, gl.COLOR_ATTACHMENT0], [gl.DEPTH_COMPONENT24, gl.DEPTH_ATTACHMENT]].map(([format, at]) => {
      const b = gl.createRenderbuffer();
      gl.bindRenderbuffer(gl.RENDERBUFFER, b); gl.renderbufferStorageMultisample(gl.RENDERBUFFER, samples, format!, w, h); gl.framebufferRenderbuffer(gl.FRAMEBUFFER, at!, gl.RENDERBUFFER, b);
      return b;
    });
    this.#sharp = { fbo, w, h, buffers };
  }

  /**
   * Tell it how long the last frame took, in milliseconds. A computer that can't keep up gets fewer pixels to draw.
   * If that doesn't help, drawing wasn't the problem (a laptop that saves power shows 30 frames a second whatever we do),
   * so it gets its sharp picture back.
   */
  keepUp(ms: number) {
    const p = this.#pace;
    if (p.settled || ms > 100) return;
    p.total += ms;
    if (++p.frames < FRAMES) return;
    const average = p.total / p.frames, drawn = this.#canvas.width * this.#canvas.height;
    p.frames = p.total = 0;
    if (p.before && average > p.before.ms * 0.92) { p.most = p.before.most; p.settled = true; }
    else if (average > TOO_SLOW && drawn > FEWEST) { p.before = { most: p.most, ms: average }; p.most = Math.max(FEWEST, drawn * 0.7); }
    else { p.before = null; return; }
    this.resize(this.width, this.height);
  }

  /** The cube goes in the middle of the page, or of its part of it. `down` lifts the horizon out of sight, so only water is left. */
  #aim(down: number) {
    const { width: w, height: h } = this, l = this.#lens;
    this.#edge = this.strip ? Math.min((this.strip - 76) / 2.3, w * 0.5, 330) : Math.min(h * 0.315, w * 0.225);
    const horizon = this.strip ? 72 + this.#edge * 1.52 : h * 0.565;
    l.horizon = 1 - (horizon - this.lift + (-0.07 * h - horizon + this.lift) * down) / h;
    l.zoom = (3 * h) / (this.#edge * FAR);
  }

  /** Where a point of the scene lands on the page, in CSS pixels. Heights count from the water. */
  project(x: number, y: number, z: number) {
    const l = this.#lens, k = this.height / (this.#cam.z - z) / l.zoom;
    return { x: l.x * this.width + (x - this.#cam.x) * k, y: this.height * (1 - l.horizon) - (y - this.#cam.y) * k };
  }

  /** How high the cube floats over the water. */
  get hover() { return HOVER; }

  /** By day it looks at the pointer, or around when nobody is there. Now and then it blinks. With less motion it looks ahead, more or less. */
  #watch({ pose, look }: Frame, dt: number, middle: { x: number; y: number }, still: boolean) {
    const e = this.#eye, t = this.#time, g = this.gaze;
    let x = 0.75 * Math.sin(t * 0.31) + 0.4 * Math.sin(t * 0.83 + 1), y = 0.5 * Math.sin(t * 0.47 + 2) + 0.2 * Math.sin(t * 1.13);
    if (still) { x *= 0.3; y *= 0.3; }
    else if (g && performance.now() - g.at < 5000) { x = (g.x - middle.x) / (this.#edge * 1.5); y = (middle.y - g.y) / (this.#edge * 1.5); }
    const far = Math.max(1, Math.hypot(x, y)), k = 1 - Math.exp((still ? -2 : -5.5) * dt);
    e.x += (x / far - e.x) * k; e.y += (y / far - e.y) * k;
    e.blink -= dt;
    if (e.blink < -0.34) e.blink = 2.4 + 4.5 * Math.random();
    e.lid = e.blink > 0 ? 1 : Math.min(1, Math.abs(e.blink + 0.12) / (e.blink > -0.12 ? 0.12 : 0.22));
    if (look.red > 0.5) e.lid *= 0.62 + 0.38 * look.surge; // without power it can hardly keep it open
    else e.lid *= 0.3 + 0.7 * Math.min(1, look.lit * 1.4);
    // turned into the cube's own frame
    return [0, 1, 2].map((c) => pose[c]! * 0.46 * e.x + pose[3 + c]! * 0.36 * e.y + pose[6 + c]! * 0.34) as [number, number, number];
  }

  draw(frame: Frame, dt: number, still = false) {
    const gl = this.#gl, { width: w, height: h } = this.#canvas, { look } = frame;
    if (gl.isContextLost() || !this.#wet || !this.#sharp || !this.#warp) return;
    const wet = this.#wet, sharp = this.#sharp, warp = this.#warp;
    this.#aim(frame.down);
    // The light mode comes and goes from the middle of the cube.
    const goal = Number(this.light), dawn = this.#dawn = still || this.#dawn === null ? goal : Math.max(0, Math.min(1, this.#dawn + ((goal ? dt : -dt) / 1.25)));
    const middle = this.project(frame.at.x, HOVER + frame.at.y, frame.at.z), lens = this.#lens, living = dawn * dawn * (3 - 2 * dawn);
    const heart = { x: (((middle.x / this.width - lens.x) * this.width) / this.height) * lens.zoom, y: (1 - middle.y / this.height - lens.horizon) * lens.zoom, size: ((this.#edge * 0.72) / this.height) * lens.zoom };
    const spread = dawn >= 1 ? 99 : dawn <= 0 ? -99 : -0.12 + 1.9 * dawn ** 2.2, eye = this.#watch(frame, dt, middle, still);
    this.#time += still ? dt / 2 : dt; // with less motion the water and the sky are slower too
    this.#drawn += dt * (look.rain + 0.02); this.#fall = (this.#fall + dt * (look.rain + 0.003)) % 2400; this.#splash += dt * Math.max(0, look.rain);
    const quiet = this.strip ? [-1, -0.9, -1, -0.9] : [0.17, 0.33, -1, -0.9];
    const use = (name: Pass, t: Target | null) => {
      const { p, u } = this.#programs[name], tw = t ? t.w : w, th = t ? t.h : h;
      gl.useProgram(p); gl.bindFramebuffer(gl.FRAMEBUFFER, t ? t.fbo : null); gl.viewport(0, 0, tw, th);
      gl.uniform2f(u("uRes"), tw, th);
      gl.uniform4f(u("uLens"), this.#lens.x, this.#lens.horizon, this.#lens.zoom, 0);
      gl.uniform3f(u("uCam"), this.#cam.x, this.#cam.y, this.#cam.z);
      gl.uniform4f(u("uDay"), heart.x, heart.y, spread, 0.045);
      return u;
    };
    const tex = (at: WebGLUniformLocation | null, unit: number, t: WebGLTexture | undefined) => { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t ?? null); gl.uniform1i(at, unit); };
    const screen = () => { gl.bindVertexArray(this.#blank); gl.drawArrays(gl.TRIANGLES, 0, 3); };

    const cube = (t: Target, which: "cube" | "pool", { state, pose, at, mirror, uFade = 0, ...lights }: Cube) => {
      const u = use("cube", t), s = this.#solid[which], data = new Float32Array(PIECES * 9);
      state.forEach((m, i) => { for (let c = 0; c < 3; c++) for (let r = 0; r < 3; r++) data[i * 9 + c * 3 + r] = m[r * 3 + c]!; });
      gl.bindBuffer(gl.ARRAY_BUFFER, s.turns); gl.bufferSubData(gl.ARRAY_BUFFER, 0, data);
      tex(u("uGlyphs"), 0, this.#textures.glyphs); tex(u("uNoise"), 1, this.#textures.noise); gl.uniform1f(u("uTime"), this.#time);
      gl.uniformMatrix3fv(u("uPose"), true, pose);
      gl.uniform3f(u("uAt"), at.x, at.y + HOVER, at.z);
      gl.uniform1f(u("uMirror"), mirror ? 1 : 0);
      gl.uniform3fv(u("uTone"), TONES.flatMap(([hex, strength]) => linear(hex, strength)));
      for (const [name, value] of Object.entries({ uFade, ...lights })) gl.uniform1f(u(name), value);
      const T = this.#time, wild = mirror ? 0 : look.red;
      gl.uniform1f(u("uAlive"), living); gl.uniform1f(u("uLid"), this.#eye.lid);
      gl.uniform4f(u("uEye"), ...eye, 1 + 0.07 * Math.sin(T * 0.9) + 0.22 * wild * look.surge);
      gl.uniform4f(u("uBulge"), 1.45 * Math.sin(T * (0.41 + 0.5 * wild)), 0.95 * Math.sin(T * 0.33 + 1.3), 1.45 * Math.cos(T * (0.41 + 0.5 * wild) + 0.6), 0.13 + 0.1 * Math.sin(T * 0.7) + 0.12 * wild);
      gl.enable(gl.DEPTH_TEST); gl.enable(gl.CULL_FACE); gl.frontFace(mirror ? gl.CW : gl.CCW);
      gl.bindVertexArray(s.vao);
      gl.drawElementsInstanced(gl.TRIANGLES, this.#count, gl.UNSIGNED_SHORT, 0, PIECES);
      gl.disable(gl.DEPTH_TEST); gl.disable(gl.CULL_FACE); gl.frontFace(gl.CCW);
    };

    // What the water remembers.
    gl.disable(gl.BLEND);
    gl.bindFramebuffer(gl.FRAMEBUFFER, wet.fbo);
    gl.clearColor(0, 0, 0, 0); gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    const landed = Math.exp(-look.pulse * 1.9);
    // A dead cube lies in the water, so where it touches there is a little of its own reflection as well.
    const own = { state: frame.cube, pose: frame.pose, at: frame.at, uGap: look.gap, uMem: frame.memory, uLit: look.lit, uRed: look.red, uHeat: look.heat, uFlash: look.flash, uSweep: look.sweep, uAmbient: look.ambient, uSurge: look.surge, uGlitch: look.glitch };
    if (look.sink > 0.05) { cube(wet, "cube", { ...own, mirror: true, uFade: 1 }); gl.clear(gl.DEPTH_BUFFER_BIT); }
    if (look.poolLit > 0.01) cube(wet, "pool", { state: frame.pool, pose: frame.under, at: frame.below, mirror: true, uGap: 0, uMem: frame.kept, uLit: look.poolLit * (0.9 + 0.2 * look.sink), uRed: 0, uHeat: 0, uFlash: landed * 1.1, uSweep: 99, uAmbient: 0.22, uSurge: 0, uGlitch: 0 });

    // By day: how the cube bends the light that passes it.
    let u: Program["u"];
    if (dawn > 0) {
      u = use("bend", warp);
      gl.uniformMatrix3fv(u("uPose"), true, frame.pose); gl.uniform3f(u("uAt"), frame.at.x, frame.at.y + HOVER, frame.at.z);
      gl.uniform4fv(u("uLayer"), frame.turn); gl.uniform1f(u("uGap"), look.gap); gl.uniform1f(u("uSunk"), look.sink);
      screen();
    }

    // The world, the cube and the rain share one sharp picture.
    u = use("world", sharp);
    gl.clear(gl.DEPTH_BUFFER_BIT);
    tex(u("uNoise"), 0, this.#textures.noise); tex(u("uCity"), 1, this.#textures.city); tex(u("uPool"), 2, wet.tex);
    tex(u("uFarTown"), 3, this.#textures.farTown); tex(u("uMidTown"), 4, this.#textures.midTown); tex(u("uNearTown"), 5, this.#textures.nearTown); gl.uniform1f(u("uSheet"), this.#sheet / SPAN);
    gl.uniform1f(u("uTime"), this.#time); gl.uniform1f(u("uDim"), look.dim); gl.uniform1f(u("uRainClock"), this.#splash * 8);
    gl.uniform1f(u("uPulse"), look.pulse); gl.uniform1f(u("uSplash"), look.splash);
    gl.uniform2f(u("uWave"), look.out, look.back);
    gl.uniform3f(u("uHole"), heart.x, heart.y, heart.size); tex(u("uWarp"), 6, warp.tex); gl.uniform1f(u("uSunk"), look.sink); gl.uniform1f(u("uDrawn"), this.#drawn);
    const alive = look.lit * (1 - look.red * 0.7), hot = look.red * look.heat * (0.62 + 0.85 * look.surge);
    gl.uniform4f(u("uGlow"), 0.007 * alive + 0.21 * hot, 0.046 * alive + 0.0036 * hot, 0.034 * alive + 0.0016 * hot, 0.11);
    gl.uniform3f(u("uFoot"), frame.at.x, frame.at.z, look.stir + look.sink * 0.35 + look.surge * 0.6); gl.uniform1f(u("uFire"), look.red);
    screen();
    cube(sharp, "cube", { ...own, mirror: false });

    gl.enable(gl.DEPTH_TEST); gl.bindVertexArray(this.#blank);
    if (dawn > 0) { // threads of ink
      u = use("strand", sharp);
      gl.uniformMatrix3fv(u("uPose"), true, frame.pose); gl.uniform3f(u("uAt"), frame.at.x, frame.at.y + HOVER, frame.at.z); gl.uniform4fv(u("uLayer"), frame.turn);
      for (const [name, value] of Object.entries({ uTime: this.#time, uGrow: look.grow, uWild: look.red * (0.35 + 0.8 * look.surge), uRed: look.red, uHeat: look.heat, uSurge: look.surge })) gl.uniform1f(u(name), value);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, glsl.STRAND, glsl.STRANDS);
    }
    gl.enable(gl.BLEND); gl.depthMask(false);
    for (const day of [0, 1]) { // by night it adds light, by day it takes light away
      if (day ? dawn <= 0 : dawn >= 1) continue;
      u = use("rain", sharp);
      if (day) gl.blendFunc(gl.ZERO, gl.ONE_MINUS_SRC_COLOR); else gl.blendFunc(gl.ONE, gl.ONE);
      tex(u("uGlyphs"), 0, this.#textures.glyphs);
      gl.uniform1f(u("uAlive"), day); gl.uniform3f(u("uAt"), frame.at.x, frame.at.y + HOVER, frame.at.z); gl.uniform1f(u("uFire"), look.red);
      gl.uniform1f(u("uFall"), this.#fall); gl.uniform1f(u("uSpeed"), look.rain); gl.uniform1f(u("uSeen"), 1 - look.dim * 0.35);
      gl.uniform1f(u("uWide"), (this.width / this.height) * lens.zoom * 1.04); gl.uniform4fv(u("uQuiet"), quiet);
      gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, this.strip ? 260 : 520);
    }
    gl.depthMask(true); gl.disable(gl.DEPTH_TEST); gl.disable(gl.BLEND);

    gl.bindFramebuffer(gl.READ_FRAMEBUFFER, sharp.fbo); gl.bindFramebuffer(gl.DRAW_FRAMEBUFFER, this.#targets[0]!.fbo);
    gl.blitFramebuffer(0, 0, w, h, 0, 0, w, h, gl.COLOR_BUFFER_BIT, gl.NEAREST);

    if (dawn < 1) for (let i = 1; i < 6; i++) { const s = this.#targets[i - 1]!; u = use("down", this.#targets[i]!); tex(u("uTex"), 0, s.tex); gl.uniform2f(u("uPx"), 1 / s.w, 1 / s.h); gl.uniform1f(u("uFirst"), i === 1 ? 1 : 0); screen(); }
    gl.enable(gl.BLEND);
    if (dawn < 1) for (let i = 4; i >= 1; i--) { const s = this.#targets[i + 1]!; u = use("up", this.#targets[i]!); tex(u("uTex"), 0, s.tex); gl.uniform2f(u("uPx"), 1 / s.w, 1 / s.h); screen(); }
    gl.disable(gl.BLEND);

    u = use("finish", null);
    tex(u("uTex"), 0, this.#targets[0]!.tex); tex(u("uBloom"), 1, this.#targets[1]!.tex);
    gl.uniform1f(u("uTime"), still ? 0 : this.#time); gl.uniform4fv(u("uQuiet"), quiet); gl.uniform1f(u("uShade"), 0.6);
    gl.uniform1f(u("uDim"), this.strip ? 0 : look.dim); gl.uniform1f(u("uVeil"), 0.42);
    gl.uniform4f(u("uTear"), middle.x / this.width, 1 - middle.y / this.height, (this.#edge * 1.15) / this.height, still ? 0 : look.glitch);
    const scale = w / this.width, labels = new Float32Array(32);
    this.shade.slice(0, 8).forEach(([x, y, a, b], i) => labels.set([(x + a / 2) * scale, (this.height - y - b / 2) * scale, (a / 2) * scale, Math.max(1, b / 2 - 4) * scale], i * 4));
    gl.uniform1i(u("uLabels"), Math.min(8, this.shade.length)); gl.uniform4fv(u("uLabel"), labels);
    screen();
  }
}
