import { useSyncExternalStore } from "react";
import { ONLINE } from "./online.ts";

export type Route = { page: "overview" | "recoveries" | "evidence" | "recording"; id: string | null };
const PAGES = ["overview", "recoveries", "evidence", "recording"] as const;

/** Kept after the #, so the built page works from any folder on any plain web server. */
export function parse(hash: string, online = ONLINE): Route {
  const [page = "", id] = hash.replace(/^#\/?/, "").split("/");
  if (online && page !== "evidence") return { page: "recording", id: null };
  return { page: PAGES.find((p) => p === page) ?? "overview", id: id ? decodeURIComponent(id) : null };
}
export const to = (page: Route["page"], id?: string) => (page === "overview" ? "#/" : `#/${page}${id ? `/${encodeURIComponent(id)}` : ""}`);

let hash = location.hash, route = parse(hash);
const current = () => (location.hash === hash ? route : ((hash = location.hash), (route = parse(hash))));
export const useRoute = () =>
  useSyncExternalStore((changed) => (addEventListener("hashchange", changed), () => removeEventListener("hashchange", changed)), current);
