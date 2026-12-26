import { useSyncExternalStore } from "react";
import { type Connection, connect } from "./connection.ts";

let shared: Connection | null = null;
const connection = () => (shared ??= connect());

/** The latest news, for the picture, which asks on every frame. */
export const liveNow = () => connection().get();
/** One connection for the whole page, however many parts of the screen use it. */
export const useLive = () => useSyncExternalStore((changed) => connection().subscribe(changed), liveNow);
