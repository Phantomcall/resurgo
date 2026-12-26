import { Fragment } from "react";

/** Keeps names like worker-0 on one line, and sets text between backticks as code. */
export function Words({ text }: { text: string }) {
  return text.split(/(`[^`]+`|[^\s`]*\w-\w[^\s`]*)/).map((part, n) =>
    n % 2 === 0 ? <Fragment key={n}>{part}</Fragment> : part.startsWith("`") ? <code key={n}>{part.slice(1, -1)}</code> : <span key={n} className="whole">{part}</span>,
  );
}
