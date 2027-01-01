import { useEffect, useState } from "react";

const STEP = 6, TOP = 24, JUMP = 200; // CSS pixels: what counts as scrolling, what still is the top of the page, and what no finger does at once

/** Whether the menu should be out of the way: after scrolling down it is, and after scrolling up or at the top it isn't. When the page itself jumps, such as to the start of a list, it stays as it was. */
export function next(away: boolean, from: number, y: number): { away: boolean; from: number } {
  if (y < TOP) return { away: false, from: y };
  if (Math.abs(y - from) < STEP) return { away, from };
  if (Math.abs(y - from) > JUMP) return { away, from: y };
  return { away: y > from, from: y };
}

export function useAway() {
  const [away, set] = useState(false);
  useEffect(() => {
    let now = { away: false, from: scrollY };
    // A phone lets the page bounce past both ends. That isn't scrolling.
    const moved = () => { now = next(now.away, now.from, Math.max(0, Math.min(scrollY, document.documentElement.scrollHeight - innerHeight))); set(now.away); };
    addEventListener("scroll", moved, { passive: true });
    return () => removeEventListener("scroll", moved);
  }, []);
  return away;
}
