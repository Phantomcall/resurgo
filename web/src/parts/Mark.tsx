import type { Mark as Kind } from "../words.ts";

/** One shape per state, so nothing depends on telling colours apart. */
export const SHAPES: Record<Kind, string> = {
  good: "M1 1h8v8H1z",
  wait: "M1 2h8v2H1zM1 6h8v2H1z",
  bad: "M2.2 1 5 3.8 7.8 1 9 2.2 6.2 5 9 7.8 7.8 9 5 6.2 2.2 9 1 7.8 3.8 5 1 2.2z",
  none: "M1 1h8v8H1zm1.6 1.6v4.8h4.8V2.6z",
};
export const Mark = ({ kind }: { kind: Kind }) => (
  <svg className="mark" data-mark={kind} viewBox="0 0 10 10" aria-hidden="true"><path fillRule="evenodd" d={SHAPES[kind]} /></svg>
);
