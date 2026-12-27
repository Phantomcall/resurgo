import { type Frame, GHOSTS, SLOTS, TOWERS } from "./director";
import { Pace } from "./pace";
import * as glsl from "./shaders";

const GLYPHS = [..."アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン0123456789ガギグゴザジズ"];
export const FLOORS = { base: 0.22, height: 7.3, roof: 7.46, half: 1.2 };
export type Tower = { x: number; z: number; yaw: number };
type Program = { p: WebGLProgram; u: (name: string) => WebGLUniformLocation | null };

export class Scene {
  /** On this page in CSS pixels. */
  width = 0; height = 0;
  towers: Tower[] = [];
  /** Label boxes in CSS pixels, so the picture stays dark behind the words: x, y, width, height. */
  shade: [number, number, number, number][] = [];
  private gl: WebGL2RenderingContext;
  private programs = {} as Record<"city" | "rain" | "down" | "up" | "finish", Program>;
  private targets: { tex: WebGLTexture; fbo: WebGLFramebuffer; w: number; h: number }[] = [];
  private glyphs: WebGLTexture;
  private pool = 0; private rain = 0; private time = 0;
  private lens = { x: 0.655, horizon: 0.43, zoom: 1.6 };
  private cam = { x: 0.35, y: 0.85, z: 0 };
  private canvas: HTMLCanvasElement;
  private pace = new Pace();

  constructor(canvas: HTMLCanvasElement) {
    const gl = canvas.getContext("webgl2", { antialias: false, alpha: false, powerPreference: "high-performance" });
    if (!gl || !gl.getExtension("EXT_color_buffer_float")) throw new Error("This browser can’t draw the scene.");
    this.gl = gl;
    this.canvas = canvas;
    const sources = { city: [glsl.quad, glsl.city], rain: [glsl.rainV, glsl.rainF], down: [glsl.quad, glsl.down], up: [glsl.quad, glsl.up], finish: [glsl.quad, glsl.finish] } as const;
    for (const name of Object.keys(sources) as (keyof typeof sources)[]) this.programs[name] = this.build(name, sources[name][0], sources[name][1]);
    gl.bindVertexArray(gl.createVertexArray());
    this.glyphs = this.print();
  }

  private build(name: string, vertex: string, fragment: string): Program {
    const gl = this.gl, p = gl.createProgram();
    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]] as const) {
      const s = gl.createShader(type)!;
      gl.shaderSource(s, source);
      gl.compileShader(s);
      if (!gl.getShaderParameter(s, gl.COMPILE_STATUS) && !gl.isContextLost()) throw new Error(`${name}: ${gl.getShaderInfoLog(s)}`);
      gl.attachShader(p, s);
    }
    gl.linkProgram(p);
    if (!gl.getProgramParameter(p, gl.LINK_STATUS) && !gl.isContextLost()) throw new Error(`${name}: ${gl.getProgramInfoLog(p)}`);
    const seen = new Map<string, WebGLUniformLocation | null>();
    return { p, u: (n) => { if (!seen.has(n)) seen.set(n, gl.getUniformLocation(p, n)); return seen.get(n)!; } };
  }

  /** Katakana, mirrored as in the film, eight by eight. */
  private print() {
    const gl = this.gl, c = new OffscreenCanvas(512, 512), x = c.getContext("2d")!;
    x.fillStyle = "#000"; x.fillRect(0, 0, 512, 512);
    x.fillStyle = "#fff"; x.font = '700 54px "Characters"'; x.textAlign = "center"; x.textBaseline = "middle";
    for (let i = 0; i < 64; i++) {
      x.save();
      x.translate((i % 8) * 64 + 32, Math.floor(i / 8) * 64 + 34);
      x.scale(-1, 1);
      x.fillText(GLYPHS[i % GLYPHS.length]!, 0, 0);
      x.restore();
    }
    const t = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, t);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.R8, gl.RED, gl.UNSIGNED_BYTE, c);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    return t;
  }

  resize(width: number, height: number) {
    this.width = width; this.height = height;
    const scale = Math.min(devicePixelRatio, Math.sqrt(this.pace.pixels / (width * height)));
    const w = Math.max(1, Math.round(width * scale)), h = Math.max(1, Math.round(height * scale)), gl = this.gl;
    if (this.canvas.width === w && this.canvas.height === h && this.targets.length) return;
    this.canvas.width = w; this.canvas.height = h;
    for (const t of this.targets) { gl.deleteTexture(t.tex); gl.deleteFramebuffer(t.fbo); }
    this.targets = Array.from({ length: 6 }, (_, i) => {
      const tw = Math.max(1, w >> i), th = Math.max(1, h >> i), tex = gl.createTexture(), fbo = gl.createFramebuffer();
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.texStorage2D(gl.TEXTURE_2D, 1, gl.R11F_G11F_B10F, tw, th);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.bindFramebuffer(gl.FRAMEBUFFER, fbo);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, tex, 0);
      return { tex, fbo, w: tw, h: th };
    });
  }

  /** Tell it how long the last frame took, in milliseconds. */
  keepUp(ms: number) {
    if (this.pace.frame(ms, this.canvas.width * this.canvas.height)) this.resize(this.width, this.height);
  }

  /** Puts the towers beside the words, or across the whole picture on a narrow screen, and the camera where it belongs. */
  aim(frame: Frame, sway: number, moving: boolean) {
    const n = frame.towers.length, wide = this.width >= 900, aspect = this.width / this.height;
    const z = 10.8 + Math.max(0, n - 2) * 2.5;
    const middle = wide ? 0.655 : 0.5;
    this.lens.zoom = wide ? 1.66 * Math.max(1, 1.42 / aspect) : 1.7;
    this.towers = Array.from({ length: n }, (_, i) => {
      const at = wide ? 0.42 + ((i + 0.42) * (n > 2 ? 0.48 : 0.52)) / n : (i + 0.5) / n;
      return { x: (at - middle) * aspect * this.lens.zoom * z + 0.35, z, yaw: n > 1 ? 0.78 - (0.26 * i) / (n - 1) : 0.6 };
    });
    this.cam.x = 0.35 + (moving ? Math.sin(sway * 0.16) * 0.12 - frame.orbit * 1.9 : 0);
    this.cam.z = moving ? frame.orbit * 0.5 : 0;
    // The camera slides past while the middle of the picture stays put.
    this.lens.x = middle + (this.cam.x - 0.35) / (z - this.cam.z) / this.lens.zoom / aspect;
    this.lens.horizon = (wide ? 0.415 : 0.43) + frame.down * 0.66;
  }

  /** Where a point of the scene lands on the page. */
  project(x: number, y: number, z: number) {
    const k = this.height / (z - this.cam.z) / this.lens.zoom;
    return { x: this.lens.x * this.width + (x - this.cam.x) * k, y: this.height * (1 - this.lens.horizon) - (y - this.cam.y) * k };
  }

  draw(frame: Frame, dt: number, moving: boolean) {
    const gl = this.gl, { width: w, height: h } = this.canvas, speed = 1 - frame.still, scale = w / this.width;
    if (gl.isContextLost()) return;
    if (moving) {
      this.time += dt;
      this.pool += dt * (0.12 + 0.88 * speed);
      this.rain += dt * (speed + 0.004);
    }
    const wide = this.width >= 900, shift = wide ? frame.down * 1.2 : frame.down * 2.4 - 1, quiet = [0.34 + shift, 0.46 + shift];
    const use = (name: keyof typeof this.programs, target: number | null) => {
      const { p, u } = this.programs[name], t = target === null ? null : this.targets[target]!;
      gl.useProgram(p);
      gl.bindFramebuffer(gl.FRAMEBUFFER, t && t.fbo);
      gl.viewport(0, 0, t ? t.w : w, t ? t.h : h);
      gl.uniform2f(u("uRes"), t ? t.w : w, t ? t.h : h);
      gl.uniform4f(u("uLens"), this.lens.x, this.lens.horizon, this.lens.zoom, 0);
      gl.uniform3f(u("uCam"), this.cam.x, this.cam.y, this.cam.z);
      return u;
    };
    const tex = (u: WebGLUniformLocation | null, unit: number, t: WebGLTexture) => { gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t); gl.uniform1i(u, unit); };
    const fill = <T>(list: T[], most: number, size: number, values: (item: T) => number[]) => {
      const out = new Float32Array(most * size);
      list.slice(0, most).forEach((item, i) => out.set(values(item), i * size));
      return out;
    };

    gl.disable(gl.BLEND);
    let u = use("city", 0);
    tex(u("uGlyphs"), 0, this.glyphs);
    gl.uniform1f(u("uPoolClock"), this.pool); gl.uniform1f(u("uRainClock"), this.rain * 8);
    gl.uniform1f(u("uDim"), frame.dim); gl.uniform1f(u("uFog"), frame.fog); gl.uniform1f(u("uSlots"), frame.slots);
    gl.uniform1i(u("uTowers"), frame.towers.length); gl.uniform1i(u("uGhosts"), frame.ghosts.length);
    gl.uniform4fv(u("uTower"), fill(this.towers, TOWERS, 4, (t) => [t.x, t.z, Math.cos(t.yaw), Math.sin(t.yaw)]));
    gl.uniform4fv(u("uState"), fill(frame.towers, TOWERS, 4, (t) => [t.power, t.crown, t.beacon, t.ember]));
    gl.uniform1fv(u("uPulse"), fill(frame.towers, TOWERS, 1, (t) => [t.pulse]));
    gl.uniform4fv(u("uBlock"), fill(frame.blocks, TOWERS * SLOTS, 4, (b) => b)); gl.uniform4fv(u("uPool"), fill(frame.pool, TOWERS * SLOTS, 4, (b) => b));
    if (frame.ghosts.length) {
      gl.uniform4fv(u("uGhost"), fill(frame.ghosts, GHOSTS, 4, (g) => g.block)); gl.uniform4fv(u("uPath"), fill(frame.ghosts, GHOSTS, 4, (g) => [...g.from, ...g.to]));
      gl.uniform1fv(u("uGhostAt"), fill(frame.ghosts, GHOSTS, 1, (g) => [g.at]));
    }
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    gl.enable(gl.BLEND); gl.blendFunc(gl.ONE, gl.ONE);
    u = use("rain", 0);
    tex(u("uGlyphs"), 0, this.glyphs);
    gl.uniform1f(u("uFall"), this.rain); gl.uniform1f(u("uSpeed"), speed); gl.uniform2fv(u("uQuiet"), quiet);
    gl.uniform1f(u("uSeen"), (1 - frame.fog * 0.85) * (1 - frame.down * 0.7));
    gl.drawArraysInstanced(gl.TRIANGLE_STRIP, 0, 4, wide ? 900 : 380);
    gl.disable(gl.BLEND);

    // Light bleeding into the wet air: shrink five times, then add the sizes back together.
    for (let i = 1; i < 6; i++) {
      const s = this.targets[i - 1]!;
      u = use("down", i);
      tex(u("uTex"), 0, s.tex); gl.uniform2f(u("uPx"), 1 / s.w, 1 / s.h); gl.uniform1f(u("uFirst"), i === 1 ? 1 : 0);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    gl.enable(gl.BLEND);
    for (let i = 4; i >= 1; i--) {
      const s = this.targets[i + 1]!;
      u = use("up", i);
      tex(u("uTex"), 0, s.tex); gl.uniform2f(u("uPx"), 1 / s.w, 1 / s.h);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    gl.disable(gl.BLEND);
    u = use("finish", null);
    tex(u("uTex"), 0, this.targets[0]!.tex); tex(u("uBloom"), 1, this.targets[1]!.tex);
    gl.uniform1f(u("uTime"), this.time); gl.uniform2fv(u("uQuiet"), quiet);
    gl.uniform1f(u("uShade"), 0.56 - 0.22 * frame.fog);
    gl.uniform1i(u("uLabels"), Math.min(32, this.shade.length));
    gl.uniform4fv(u("uLabel"), fill(this.shade, 32, 4, ([x, y, a, b]) => [(x + a / 2) * scale, (this.height - y - b / 2) * scale, (a / 2) * scale, Math.max(1, b / 2 - 4) * scale]));
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }
}
