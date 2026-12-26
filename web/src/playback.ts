import type { Script } from "./replay.ts";

/** Where a replay is. The stage moves it on, once per frame. */
export class Playback {
  t = 0;
  playing = true;
  readonly script: Script;
  private version = 0;
  private told = 0;
  private listeners = new Set<() => void>();
  constructor(script: Script) { this.script = script; }

  tick(dt: number) {
    if (!this.playing) return;
    this.t = Math.min(this.script.length, this.t + dt);
    if (this.t >= this.script.length) this.playing = false;
    // The words need far fewer updates than the picture.
    if (!this.playing || this.t - this.told > 0.1 || this.t < this.told) this.tell();
  }
  seek(t: number) { this.t = Math.min(this.script.length, Math.max(0, t)); this.tell(); }
  toggle() {
    if (!this.playing && this.t >= this.script.length) this.t = 0;
    this.playing = !this.playing;
    this.tell();
  }
  private tell() { this.told = this.t; this.version++; this.listeners.forEach((l) => l()); }
  subscribe = (l: () => void) => (this.listeners.add(l), () => void this.listeners.delete(l));
  snapshot = () => this.version;
}
