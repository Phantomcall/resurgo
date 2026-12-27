/** Light mode. The night is the page's own look. The day is there for whoever chooses it, and it is remembered. */
import { useLayoutEffect, useRef, useState } from "react";

export function useLight(still: boolean) {
  const [light, set] = useState(() => localStorage.getItem("mode") === "light");
  const first = useRef(true);
  useLayoutEffect(() => {
    const words = () => {
      document.documentElement.dataset.mode = light ? "light" : "dark";
      document.querySelector('meta[name="theme-color"]')?.setAttribute("content", light ? "#ffffff" : "#061512");
    };
    // The white comes out of the cube and goes back into it, so the words change colour when it passes them.
    const wait = first.current || still ? 0 : light ? 680 : 430;
    first.current = false;
    if (!wait) { words(); return; }
    const timer = setTimeout(words, wait);
    return () => clearTimeout(timer);
  }, [light]);
  return [light, () => { localStorage.setItem("mode", light ? "dark" : "light"); set(!light); }] as const;
}
