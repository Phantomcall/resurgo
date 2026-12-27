import { useEffect, useRef, useState } from "react";
import { Director, type Label, type View } from "../scene/director.ts";
import { FLOORS, Scene } from "../scene/scene.ts";
import { SHAPES } from "./Mark.tsx";

type Props = {
  /** Changes when the picture is about something else, such as a replay instead of the live cluster. */
  subject: string;
  read: () => View;
  tick: (dt: number) => void;
  /** No drifting, no falling, no sliding: the picture changes only when the facts do. */
  still: boolean;
  /** Called when this browser can't draw the scene. The page then shows a table instead. */
  onFail: (failed: boolean) => void;
};

class Labels {
  private all = new Map<string, { el: HTMLElement; key: string; w: number; h: number }>();
  private root: HTMLElement;
  private corner: [number, number, number, number] | null = null;
  constructor(root: HTMLElement) { this.root = root; }
  measure() {
    for (const l of this.all.values()) { l.w = l.el.offsetWidth; l.h = l.el.offsetHeight; }
    // The small words in the corner also stand in the rain. On a phone, the header is above the picture.
    const tools = document.querySelector(".tools")?.getBoundingClientRect(), own = this.root.getBoundingClientRect();
    this.corner = tools && tools.top >= own.top && own.top + scrollY === 0 && this.root.offsetWidth ? [tools.left, tools.top + scrollY, tools.width, tools.height] : null;
  }
  place(labels: Label[], scene: Scene, slots: number, shown: boolean) {
    const now = new Set(labels.map((l) => l.id));
    scene.shade = shown && this.corner ? [this.corner] : [];
    this.root.style.opacity = shown ? "" : "0";
    // With three or more towers there is no room for words beside a machine that is fine. Its mark still says so.
    const tight = scene.towers.length > 2;
    this.root.classList.toggle("tight", tight);
    for (const [id, l] of this.all) {
      if (now.has(id)) continue;
      if (l.key) { l.key = ""; l.el.dataset.gone = ""; setTimeout(() => { if (!l.key) { l.el.remove(); this.all.delete(id); } }, 400); }
    }
    for (const label of labels) {
      let l = this.all.get(label.id);
      if (!l) {
        l = { el: document.createElement("div"), key: "", w: 0, h: 0 };
        l.el.className = `tag ${label.kind}`;
        this.root.append(l.el);
        this.all.set(label.id, l);
      }
      const said = tight ? label.text.replace("Snapshot ", "") : label.text;
      const key = `${tight} ${label.mark} ${label.name} ${said}`;
      if (l.key !== key) {
        l.key = key;
        delete l.el.dataset.gone;
        l.el.dataset.mark = label.mark;
        const text = document.createElement("span");
        if (label.name || label.mark !== "none") text.innerHTML = `<svg class="mark" data-mark="${label.mark}" viewBox="0 0 10 10"><path fill-rule="evenodd" d="${SHAPES[label.mark]}"/></svg>`;
        const words = document.createElement("span");
        words.textContent = said;
        text.append(words);
        const name = document.createElement("b");
        name.textContent = label.name;
        l.el.replaceChildren(...(label.name ? [name, text] : [text]));
        l.w = l.el.offsetWidth; l.h = l.el.offsetHeight;
      }
      const tower = scene.towers[label.tower]!, c = Math.cos(tower.yaw) * FLOORS.half, s = Math.sin(tower.yaw) * FLOORS.half;
      let x: number, y: number;
      if (label.kind === "worker") { // above the near corner of the roof
        const p = scene.project(tower.x + s - c, FLOORS.roof, tower.z - c - s);
        x = p.x - l.w / 2; y = p.y - 14 - l.h;
      } else { // beside the right-hand corner
        const pitch = FLOORS.height / slots, middle = FLOORS.base + pitch * (label.slot + 0.46);
        const p = scene.project(tower.x + c + s, label.kind === "snapshot" ? -middle : middle, tower.z + s - c);
        x = p.x + 18; y = p.y - l.h / 2;
        if (y > scene.height - 24) { l.el.style.visibility = "hidden"; continue; }
      }
      l.el.style.visibility = "";
      l.el.style.transform = `translate3d(${x.toFixed(2)}px,${y.toFixed(2)}px,0)`;
      if (shown && l.w) scene.shade.push([x, y, l.w, l.h]);
    }
  }
}

export function Stage(props: Props) {
  const canvas = useRef<HTMLCanvasElement>(null), tags = useRef<HTMLDivElement>(null);
  const latest = useRef(props);
  const [again, setAgain] = useState(0);
  useEffect(() => { latest.current = props; });

  useEffect(() => {
    const el = canvas.current!;
    let scene: Scene, frame = 0, over = false;
    /** Without a picture, a replay still has to go on: the table shows it. */
    const flat = () => {
      cancelAnimationFrame(frame);
      let last = performance.now();
      const loop = (at: number) => { frame = requestAnimationFrame(loop); latest.current.tick(Math.min(0.25, Math.max(0, at - last) / 1000)); last = at; };
      frame = requestAnimationFrame(loop);
      latest.current.onFail(true);
    };
    const lost = (e: Event) => { e.preventDefault(); flat(); };
    const restored = () => setAgain((n) => n + 1);
    el.addEventListener("webglcontextlost", lost);
    el.addEventListener("webglcontextrestored", restored);
    const labels = new Labels(tags.current!);
    const sizes = new ResizeObserver(() => { scene.resize(el.clientWidth, el.clientHeight); labels.measure(); });
    const corner = new ResizeObserver(() => labels.measure()), tools = document.querySelector(".tools");
    if (tools) corner.observe(tools);

    // A canvas can't ask for a font by itself, so load the characters before printing them.
    void document.fonts.load('700 54px "Characters"', "アイウ012").catch(() => {}).then(() => {
      if (over) return;
      try { scene = new Scene(el); } catch (error) { console.error(error); flat(); return; }
      latest.current.onFail(false);
      scene.resize(el.clientWidth, el.clientHeight);
      sizes.observe(el);
      void document.fonts.ready.then(() => labels.measure());
      let director = new Director(), subject = latest.current.subject, last = performance.now(), sway = 0, drawn = -Infinity, down = 0, count = 0;
      const loop = (at: number) => {
        frame = requestAnimationFrame(loop);
        const { still, read, tick, subject: now } = latest.current;
        if (still && at - drawn < 200 && subject === now) return;
        // The first frame can be stamped earlier than the moment the scene was ready.
        if (!still) scene.keepUp(at - last);
        const dt = Math.min(still ? 0.25 : 0.05, Math.max(0, at - last) / 1000);
        last = at; drawn = at;
        if (subject !== now) { subject = now; director = new Director(down); }
        tick(dt);
        if (!still) sway += dt;
        const { frame: picture, labels: words } = director.update(read(), dt, still);
        down = picture.down;
        scene.aim(picture, sway, !still);
        labels.place(words, scene, picture.slots, picture.down < 0.02);
        scene.draw(picture, dt, !still);
        el.dataset.frames = String(++count);
      };
      frame = requestAnimationFrame(loop);
    });
    return () => {
      over = true;
      cancelAnimationFrame(frame);
      sizes.disconnect();
      corner.disconnect();
      el.removeEventListener("webglcontextlost", lost);
      el.removeEventListener("webglcontextrestored", restored);
      tags.current?.replaceChildren();
    };
  }, [again]);

  return (
    <div className="stage" aria-hidden="true">
      <canvas ref={canvas} />
      <div className="tags" ref={tags} />
    </div>
  );
}
