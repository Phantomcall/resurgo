/** The picture behind the page: the cube, its copy in the water and the city. */
import { useEffect, useRef, useState } from "react";
import { SHAPES } from "../parts/Mark.tsx";
import "./cube.css";
import { Director } from "./director.ts";
import { type View, type Words, facts } from "./follow.ts";
import { Scene } from "./scene.ts";

type Props = {
  /** Changes when the picture is about something else, such as a replay instead of the live cluster. */
  subject: string;
  read: () => View;
  tick: (dt: number) => void;
  /** No drifting, no falling, no sliding: the picture changes only when the facts do. */
  still: boolean;
  /** The light mode: a white world, and the cube is a void in it. */
  light: boolean;
  /** Called when this browser can't draw the scene. The page then shows a table instead. */
  onFail: (failed: boolean) => void;
};

/** The same rule as in styles.css: on a small screen the cube is above the words, not beside them. */
const SMALL = "(max-width: 899px)";
const MENU = 66; // its height, in CSS pixels
/** The picture stays quiet behind these, so the words are easy to read wherever the light is. The menu of a phone has a ground of its own. */
const WORDS = "nav, .tools, .says, .player, .table", BELOW = ".says, .player, .table";
/** On a small screen the picture moves up with the page, a little slower, so the cube is gone before the words get to where it was. */
const SLOWER = 0.7;

class Label {
  #el = document.createElement("div"); #key = ""; #w = 0; #h = 0;
  constructor(kind: string, root: HTMLElement) { this.#el.className = `tag ${kind}`; this.#el.hidden = true; root.append(this.#el); }
  measure() { this.#w = this.#el.offsetWidth; this.#h = this.#el.offsetHeight; }
  say(words: Words | null) {
    const key = words ? `${words.mark} ${words.name} ${words.text}` : "";
    if (key === this.#key) return;
    this.#key = key;
    this.#el.hidden = !words;
    if (!words) { this.#w = 0; return; }
    this.#el.dataset.mark = words.mark;
    const name = document.createElement("b"), line = document.createElement("span"), text = document.createElement("span");
    name.textContent = words.name;
    text.textContent = words.text;
    if (words.mark !== "none") line.innerHTML = `<svg class="mark" data-mark="${words.mark}" viewBox="0 0 10 10"><path fill-rule="evenodd" d="${SHAPES[words.mark]}"/></svg>`;
    line.append(text);
    this.#el.replaceChildren(...(words.name ? [name, line] : [line]));
    this.measure();
  }
  /** `side` is how much of the label sits to the left of the point. It stays under the menu, and between `start` and `end` if there is room. */
  put(scene: Scene, point: { x: number; y: number }, side: number, above: boolean, start = 12, end = scene.width - 12) {
    if (!this.#w) return; // nothing to say, or no room for it on a small screen
    const x = Math.max(12, Math.min(end - this.#w, Math.max(start, point.x - this.#w * side))), y = Math.max(MENU, Math.min(scene.height - this.#h - 24, above ? point.y - this.#h : point.y));
    this.#el.style.transform = `translate3d(${x.toFixed(1)}px,${y.toFixed(1)}px,0)`;
    scene.shade.push([x, y, this.#w, this.#h]);
  }
}

export function Stage(props: Props) {
  const stage = useRef<HTMLDivElement>(null), canvas = useRef<HTMLCanvasElement>(null), tags = useRef<HTMLDivElement>(null);
  const latest = useRef(props);
  const [again, setAgain] = useState(0);
  useEffect(() => { latest.current = props; });

  useEffect(() => {
    const el = canvas.current!, root = stage.current!, names = tags.current!, off = new AbortController(), { signal } = off;
    let scene: Scene | null = null, director = new Director(), frame = 0, gone = false;
    /** Without a picture, a replay still has to go on: the table shows it. */
    const flat = () => {
      cancelAnimationFrame(frame);
      let last = performance.now();
      const loop = (at: number) => { frame = requestAnimationFrame(loop); latest.current.tick(Math.min(0.25, Math.max(0, at - last) / 1000)); last = at; };
      frame = requestAnimationFrame(loop);
      latest.current.onFail(true);
    };
    el.addEventListener("webglcontextlost", (e) => { e.preventDefault(); gone = true; flat(); }, { signal });
    el.addEventListener("webglcontextrestored", () => setAgain((n) => n + 1), { signal });

    // Drag the cube to turn it.
    let grip: { id: number; x: number; y: number } | null = null;
    const release = (e: PointerEvent) => { if (grip?.id !== e.pointerId) return; grip = null; delete root.dataset.held; director.hold(false); };
    root.addEventListener("pointerdown", (e) => {
      if (e.button) return;
      grip = { id: e.pointerId, x: e.clientX, y: e.clientY };
      root.setPointerCapture(e.pointerId);
      root.dataset.held = "";
      director.hold(true);
    }, { signal });
    root.addEventListener("pointermove", (e) => {
      if (grip?.id !== e.pointerId) return;
      director.hold(true, (e.clientX - grip.x) * 0.0085, (e.clientY - grip.y) * 0.0065);
      grip.x = e.clientX; grip.y = e.clientY;
    }, { signal });
    // By day, something in the cube follows the pointer.
    addEventListener("pointermove", (e) => { if (!scene) return; const b = el.getBoundingClientRect(); scene.gaze = { x: e.clientX - b.x, y: e.clientY - b.y, at: performance.now() }; }, { signal });
    root.addEventListener("pointerup", release, { signal });
    root.addEventListener("pointercancel", release, { signal });

    const top = new Label("worker", names), low = new Label("snapshot", names);
    const small = matchMedia(SMALL);
    const fit = () => { if (!scene) return; scene.strip = small.matches ? Math.max(el.clientHeight / 2, 290) : 0; scene.resize(el.clientWidth, el.clientHeight); top.measure(); low.measure(); };
    const sizes = new ResizeObserver(fit);

    // A canvas can't ask for a font by itself, so load the characters before printing them.
    void document.fonts.load('700 54px "Characters"', "アイウ012").catch(() => {}).then(async () => {
      if (signal.aborted) return;
      try { scene = await Scene.open(el, signal); } catch (error) { if (signal.aborted) return; console.error(error); flat(); return; }
      if (signal.aborted || gone) return;
      latest.current.onFail(false);
      const picture = scene;
      fit();
      sizes.observe(el);
      void document.fonts.ready.then(() => { top.measure(); low.measure(); });

      let subject = "", last = performance.now(), drawn = -Infinity, count = 0, scrolled = 0;
      const loop = (at: number) => {
        frame = requestAnimationFrame(loop);
        const { still, light, read, tick, subject: now } = latest.current;
        picture.light = light;
        const lift = picture.strip && Math.max(0, scrollY) * SLOWER;
        if (still && at - drawn < 200 && subject === now && !grip && lift === scrolled) return;
        picture.lift = scrolled = lift;
        // The first frame can be stamped earlier than the moment the scene was ready.
        if (!still) picture.keepUp(at - last);
        const dt = Math.min(still ? 0.25 : 0.05, Math.max(0, at - last) / 1000);
        last = drawn = at;
        if (subject !== now) { subject = now; director = new Director(director.down, now !== "live"); }
        tick(dt);
        const view = read(), known = facts(view), shown = director.update(known, dt, still, view.down);

        // The cube's own words float over it. Its copy in the water says which formation it is, and how old.
        names.style.opacity = shown.down < 0.02 ? "" : "0";
        top.say(known.top);
        low.say(known.low && { name: director.name, ...known.low });
        picture.shade = [];
        if (shown.down < 0.02) {
          const from = el.getBoundingClientRect(), page = root.parentElement!, beside = (words: string) => (picture.strip ? undefined : page.querySelector(words)?.getBoundingClientRect());
          const says = beside(".says"), list = beside(".table"), end = list && list.x - from.x - 24;
          top.put(picture, picture.project(shown.at.x, picture.hover + shown.at.y + 2.45, shown.at.z), 0.5, true, says && says.right - from.x + 16, end);
          const by = picture.project(shown.below.x + 2.5, -picture.hover - shown.below.y + 1.25, shown.below.z);
          low.put(picture, by, 0, false, undefined, list && list.bottom - from.y > by.y - 16 ? end : undefined); // a long list of servers reaches down to it
          for (const words of page.querySelectorAll(picture.strip ? BELOW : WORDS)) { const b = words.getBoundingClientRect(); picture.shade.push([b.x - from.x, b.y - from.y, b.width, b.height]); }
        }
        picture.draw(shown, dt, still);
        el.dataset.frames = String(++count);
      };
      frame = requestAnimationFrame(loop);
    });

    return () => { off.abort(); cancelAnimationFrame(frame); sizes.disconnect(); names.replaceChildren(); };
  }, [again]);

  return (
    <div className="stage" ref={stage} aria-hidden="true">
      <canvas ref={canvas} />
      <div className="tags" ref={tags} />
    </div>
  );
}
