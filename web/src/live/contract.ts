/**
 * The status API, as section 8 of the PRD describes it. Without `may_retry`, `refused` and `called_off`, every recovery
 * that failed looks as if it needs a person. Without `restarted`, a machine that lost its memory looks as if it is down.
 * Every answer is checked here, so a change on the server shows up as one clear message
 * and not as a wrong number on the screen.
 */
export const STEPS = ["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting", "done"] as const;
export type Step = (typeof STEPS)[number];
const STATES = ["protected", "unprotected", "recovering", "failed"] as const;
export type MachineState = (typeof STATES)[number];
export const KINDS = ["snapshot_ready", "worker_health", "recovery_step", "alert"] as const;

/** All times are milliseconds since 1970, on the cluster's clock. */
export type Machine = {
  name: string;
  /** Null while it is on no server: when it is stopped, and between its old copy and its new one. Also when two machines share the name. */
  worker: string | null;
  state: MachineState;
  last_ready_point: string | null;
  last_ready_at: number | null;
  strict: boolean;
  warning: string | null;
};
export type Worker = {
  name: string;
  /** What virtax says. It needs 7 to 15 seconds to notice that a server is gone. */
  health: "alive" | "dead";
  /** What the server's power control says, asked every second. After a power cut it knows long before virtax does. */
  power: "on" | "off" | "unknown";
  /** When the server last answered Resurgo's own check, one a second. A server can answer while its virtax program hangs. */
  last_heard_at: number | null;
};
export type Status = { machines: Machine[]; workers: Worker[] };
/** Lifeline saves a step before doing it, so `at` is when the step began. For `done`, it is the end. */
export type StepTime = { step: Step; at: number };
export type Recovery = {
  id: string;
  machine: string;
  /** Null when someone asked to restore a machine that Lifeline doesn't know. */
  from: string | null;
  to: string | null;
  point: string | null;
  result: "running" | "done" | "failed";
  /** Why it failed, in Lifeline's words. */
  reason: string | null;
  /** It failed, but nobody has to act: Lifeline goes on by itself. */
  may_retry: boolean;
  /** A restore by hand that was turned down before anything was done. It says nothing about the machine. */
  refused: boolean;
  /** The server was alive again before Lifeline asked for its power to be cut, so the machine was left there. It may have restarted. */
  called_off: boolean;
  /** Nothing was tried: Lifeline saw that the machine had started again without its memory. `point` is its last good snapshot. */
  restarted: boolean;
  /** In strict mode: the writes after the restored snapshot, which the new copy was told again, and how many it answered differently. */
  heard: { writes: number; differed: number } | null;
  steps: StepTime[];
};
export type Event = {
  at: number;
  kind: (typeof KINDS)[number];
  machine: string | null;
  worker: string | null;
  recovery: string | null;
  detail: string | null;
};

export class ContractError extends Error {}

type Read<T> = (value: unknown, where: string) => T;

function wrong(where: string, wanted: string, value: unknown): never {
  const got = value === undefined ? "nothing" : (JSON.stringify(value) ?? String(value)).slice(0, 60);
  throw new ContractError(`${where} should be ${wanted}, but it is ${got}`);
}
export const text: Read<string> = (v, w) => (typeof v === "string" ? v : wrong(w, "text", v));
export const flag: Read<boolean> = (v, w) => (typeof v === "boolean" ? v : wrong(w, "true or false", v));
export const number: Read<number> = (v, w) => (typeof v === "number" ? v : wrong(w, "a number", v));
export const time: Read<number> = (v, w) => {
  const at = typeof v === "string" ? Date.parse(v) : NaN;
  return Number.isNaN(at) ? wrong(w, "a time", v) : at;
};
export const oneOf = <const T extends string>(words: readonly T[]): Read<T> => (v, w) =>
  words.find((word) => word === v) ?? wrong(w, `one of ${words.join(", ")}`, v);
/** Missing and null mean the same here: Rust's serde can be set to do either. */
export const maybe = <T>(read: Read<T>): Read<T | null> => (v, w) => (v === undefined || v === null ? null : read(v, w));
export const list = <T>(read: Read<T>): Read<T[]> => (v, w) =>
  Array.isArray(v) ? v.map((item, n) => read(item, `${w}[${n}]`)) : wrong(w, "a list", v);
export const shape = <T extends object>(fields: { [K in keyof T]: Read<T[K]> }): Read<T> => (v, w) => {
  if (typeof v !== "object" || v === null || Array.isArray(v)) return wrong(w, "an object", v);
  const given = v as Record<string, unknown>;
  return Object.fromEntries(
    Object.entries<Read<unknown>>(fields as Record<string, Read<unknown>>).map(([key, read]) => [key, read(given[key], `${w}.${key}`)]),
  ) as T;
};

export const status: Read<Status> = shape<Status>({
  machines: list(
    shape<Machine>({
      name: text,
      worker: maybe(text),
      state: oneOf(STATES),
      last_ready_point: maybe(text),
      last_ready_at: maybe(time),
      strict: flag,
      warning: maybe(text),
    }),
  ),
  workers: list(
    shape<Worker>({ name: text, health: oneOf(["alive", "dead"]), power: oneOf(["on", "off", "unknown"]), last_heard_at: maybe(time) }),
  ),
});

export const recoveries: Read<Recovery[]> = list(
  shape<Recovery>({
    id: text,
    machine: text,
    from: maybe(text),
    to: maybe(text),
    point: maybe(text),
    result: oneOf(["running", "done", "failed"]),
    reason: maybe(text),
    may_retry: (v, w) => maybe(flag)(v, w) ?? false,
    refused: (v, w) => maybe(flag)(v, w) ?? false,
    called_off: (v, w) => maybe(flag)(v, w) ?? false,
    restarted: (v, w) => maybe(flag)(v, w) ?? false,
    heard: maybe(shape({ writes: number, differed: number })),
    steps: list(shape<StepTime>({ step: oneOf(STEPS), at: time })),
  }),
);

export const event: Read<Event> = shape<Event>({
  at: time,
  kind: oneOf(KINDS),
  machine: maybe(text),
  worker: maybe(text),
  recovery: maybe(text),
  detail: maybe(text),
});
