import { useSyncExternalStore } from "react";
import { ONLINE } from "../online.ts";
import { type Connection, type Live, connect } from "./connection.ts";

let shared: Connection | null = null;
const connection = () => (shared ??= ONLINE ? nobody() : connect());

/** Online, there is no cluster to ask. */
function nobody(): Connection {
  const live: Live = { link: "connecting", status: null, recoveries: [], alerts: [], heardAt: null, clockAhead: 0, problem: null };
  return { get: () => live, subscribe: () => () => {}, close: () => {} };
}

/** The latest news, for the picture, which asks on every frame. */
export const liveNow = () => connection().get();
/** One connection for the whole page, however many parts of the screen use it. */
export const useLive = () => useSyncExternalStore((changed) => connection().subscribe(changed), liveNow);
