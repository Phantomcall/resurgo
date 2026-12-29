import { ContractError, KINDS, type Event, type Recovery, type Status, event, recoveries, status } from "./contract.ts";

export type Live = {
  /** `lost` means the last good news is too old to be shown as the present. */
  link: "connecting" | "live" | "lost";
  status: Status | null;
  recoveries: Recovery[];
  /** Newest first. Only those sent while this page was open. */
  alerts: Event[];
  /** When each snapshot seen while this page was open was ready. A recovery only names its snapshot. */
  readyAt?: ReadonlyMap<string, number>;
  /** When good news last came, on this computer's clock. */
  heardAt: number | null;
  /** Add this to this computer's time to get the cluster's. */
  clockAhead: number;
  /** The cluster's time when it gave the last good answer. Comparing its own times with this needs no other clock. */
  saidAt?: number;
  /** Why the last try failed, in words for the screen. */
  problem: string | null;
  /** The API answers, but not in the shape we agreed. That needs a fix in code, not a tunnel. */
  unreadable?: boolean;
  /** The API answers, but only to say why it has no news: its own words. A tunnel doesn't help here either. */
  told?: string | null;
};

const ASK_EVERY = 1000;
const GIVE_UP_AFTER = 2000;
/** Three tries that all hang. One slow moment on a weak connection is no outage. */
const LOST_AFTER = 3 * GIVE_UP_AFTER;
const ALERTS_KEPT = 50;
const SNAPSHOTS_KEPT = 5000;
/** The Date header only counts whole seconds, so smaller differences can't be told from none. */
const CLOCKS_AGREE_WITHIN = 2000;

/** The API's 503. It sends the reason as plain text. */
class NoNews extends Error {}

export type Connection = { get: () => Live; subscribe: (changed: () => void) => () => void; close: () => void };

/**
 * Follows the status API. Events make it ask again at once. It also asks every second, so a silent
 * or broken event stream can only delay the screen, never freeze it on old news.
 */
export function connect(base = ""): Connection {
  const readyAt = new Map<string, number>();
  let live: Live = { link: "connecting", status: null, recoveries: [], alerts: [], readyAt, heardAt: null, clockAhead: 0, problem: null };
  let stream: EventSource | null = null;
  let asking = false;
  let askAgain = false;
  const started = Date.now();
  const closed = new AbortController();
  const listeners = new Set<() => void>();

  const set = (change: Partial<Live>) => {
    live = { ...live, ...change };
    listeners.forEach((changed) => changed());
  };

  async function read<T>(path: string, check: (value: unknown, where: string) => T) {
    const sent = Date.now();
    const answer = await fetch(base + path, { cache: "no-store", signal: AbortSignal.any([closed.signal, AbortSignal.timeout(GIVE_UP_AFTER)]) });
    if (!answer.ok) {
      const why = answer.status === 503 && answer.headers.get("content-type")?.startsWith("text/plain") ? reason(await answer.text()) : "";
      throw why ? new NoNews(why) : new Error(`The status API answered with error ${answer.status}.`);
    }
    const got = Date.now();
    const value = check(await answer.json(), path);
    const theirs = Date.parse(answer.headers.get("date") ?? "") + 500;
    return { value, theirs, ahead: theirs - (sent + got) / 2 };
  }

  async function ask() {
    if (asking) {
      askAgain = true;
      return;
    }
    asking = true;
    try {
      const [now, past] = await Promise.all([read("/v1/status", status), read("/v1/recoveries", recoveries)]);
      if (closed.signal.aborted) return;
      for (const m of now.value.machines) if (m.last_ready_point !== null && m.last_ready_at !== null) readyAt.set(m.last_ready_point, m.last_ready_at);
      for (const oldest of readyAt.keys()) if (readyAt.size > SNAPSHOTS_KEPT) readyAt.delete(oldest); else break;
      set({
        link: "live",
        status: now.value,
        recoveries: past.value,
        heardAt: Date.now(),
        clockAhead: Math.abs(now.ahead) > CLOCKS_AGREE_WITHIN ? now.ahead : 0,
        saidAt: now.theirs || Date.now(), // a server may leave out the header
        problem: null,
        unreadable: false,
        told: null,
      });
      listen();
    } catch (error) {
      if (!closed.signal.aborted) set({
        problem: explain(error),
        unreadable: error instanceof ContractError || error instanceof SyntaxError,
        told: error instanceof NoNews ? error.message : null,
        link: tooOld() ? "lost" : live.link,
      });
    } finally {
      asking = false;
      if (askAgain && !closed.signal.aborted) {
        askAgain = false;
        void ask();
      }
    }
  }

  const tooOld = () => Date.now() - (live.heardAt ?? started) >= LOST_AFTER;

  /** A browser never reopens a stream that was refused, so open a new one once the API answers. */
  function listen() {
    if (stream && stream.readyState !== EventSource.CLOSED) return;
    stream = new EventSource(`${base}/v1/events`);
    const heard = (message: MessageEvent<string>) => {
      try {
        const news = event(JSON.parse(message.data), "/v1/events");
        if (news.kind === "alert") set({ alerts: [news, ...live.alerts].slice(0, ALERTS_KEPT) });
      } catch (error) {
        set({ problem: explain(error) });
      }
      void ask();
    };
    // Works whether or not the server names its events.
    for (const name of ["message", ...KINDS]) stream.addEventListener(name, heard as EventListener);
  }

  const timer = setInterval(() => {
    if (live.link !== "lost" && tooOld()) set({ link: "lost" });
    void ask();
  }, ASK_EVERY);
  void ask();

  return {
    get: () => live,
    subscribe(changed) {
      listeners.add(changed);
      return () => listeners.delete(changed);
    },
    close() {
      clearInterval(timer);
      closed.abort();
      stream?.close();
      listeners.clear();
    },
  };
}

/** The page counts the seconds itself, so leave out how long the API has been waiting. */
const reason = (text: string) => text.trim().replace(/^no fresh answer for \d+ s: /, "").slice(0, 300);

function explain(error: unknown): string {
  if (error instanceof NoNews) return `The status API has no news: ${error.message}`;
  if (error instanceof ContractError) return `The status API sent something unexpected: ${error.message}.`;
  if (error instanceof SyntaxError) return "The status API sent something that isn’t JSON.";
  if (error instanceof DOMException && error.name === "TimeoutError") return "The status API took too long to answer.";
  if (error instanceof TypeError) return "Can’t reach the status API. Is the SSH tunnel open?";
  return error instanceof Error ? error.message : String(error);
}
