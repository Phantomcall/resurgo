import type { Recovery } from "../live/contract.ts";
import { byHand, timings } from "../live/view.ts";
import { stepWords } from "../words.ts";
import { Mark } from "./Mark.tsx";

/** The steps, each with the time it began, counted from the first one. */
export function Steps({ recovery, now }: { recovery: Recovery; now: number }) {
  const words = stepWords(recovery, byHand(recovery));
  return (
    <ol className="steps" aria-label={`Steps of bringing ${recovery.machine} back`}>
      {timings(recovery, now).steps.map((s) => (
        <li key={s.step} data-state={s.state} aria-current={s.state === "current" ? "step" : undefined}>
          <span>{s.after === null ? "" : `${s.after.toFixed(2)} s`}</span>
          <span>
            {words[s.step]}
            {s.state === "stopped" && <em><Mark kind="bad" />Stopped here</em>}
          </span>
        </li>
      ))}
    </ol>
  );
}
