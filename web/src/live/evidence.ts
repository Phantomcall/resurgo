/** The saved runs, from the file that `resurgo-report` writes. Works with no cluster running. */
import { STEPS, type Step, flag, list, maybe, number, oneOf, shape, text, time } from "./contract.ts";

const FAULTS = ["power", "network", "pause"] as const;
const OUTCOMES = ["pass", "fail", "not_run"] as const;
export type Outcome = (typeof OUTCOMES)[number];
export type Timeline = { machine: string; from: string | null; to: string | null; steps: { step: Step; after_ms: number }[] };
export type Run = {
  run: string;
  counted: boolean;
  fault: (typeof FAULTS)[number];
  strict: boolean;
  seed: number;
  commit: string;
  fault_at: number;
  /** Null when the service never answered again. */
  first_good_answer_ms: number | null;
  /** Null when the new copy never confirmed a write. In strict mode that takes longer than the first answer. */
  first_confirmed_write_ms: number | null;
  data_lost_ms: number | null;
  writes_confirmed: number;
  /** Promises 1 to 5, in order. */
  promises: Outcome[];
  /** Quorum's reason for each of them. Null in a run that was saved without. */
  reasons: (string | null)[];
  /** Damage in the service's log that no promise is about. Any of it fails the run. */
  strange: string[];
  result: Outcome;
  recovery: string | null;
  timeline: Timeline | null;
};
/** A run that ended before Quorum could judge it, and why. */
export type BrokenOff = { run: string; why: string };
export type Evidence = { counted_from: number; runs: Run[]; /** Null when there is none. */ broken_off: BrokenOff[] | null };

const read = shape<Evidence>({
  counted_from: time,
  runs: list(
    shape<Run>({
      run: text,
      counted: flag,
      fault: oneOf(FAULTS),
      strict: flag,
      seed: number,
      commit: text,
      fault_at: time,
      first_good_answer_ms: maybe(number),
      first_confirmed_write_ms: maybe(number),
      data_lost_ms: maybe(number),
      writes_confirmed: number,
      promises: list(oneOf(OUTCOMES)),
      reasons: list(maybe(text)),
      strange: list(text),
      result: oneOf(OUTCOMES),
      recovery: maybe(text),
      timeline: maybe(
        shape<Timeline>({ machine: text, from: maybe(text), to: maybe(text), steps: list(shape({ step: oneOf(STEPS), after_ms: number })) }),
      ),
    }),
  ),
  broken_off: maybe(list(shape<BrokenOff>({ run: text, why: text }))),
});

export const parseEvidence = (value: unknown) => read(value, "evidence.json");

export async function loadEvidence(): Promise<Evidence> {
  const answer = await fetch(new URL("evidence.json", document.baseURI));
  // Some web servers answer a missing file with a page of their own.
  if (!answer.ok || !answer.headers.get("content-type")?.includes("json")) throw new Error("The file evidence.json is missing. To write it, run “cargo run -p resurgo-report” in the repository.");
  return parseEvidence(await answer.json());
}

/** Failed runs first, then the newest, so a failure is never below the fold. */
export function worstFirst(runs: Run[]): Run[] {
  const failed = (r: Run) => Number(r.result === "fail");
  return [...runs].sort((a, b) => failed(b) - failed(a) || b.fault_at - a.fault_at);
}
