/** `npm run build:online` makes the page at https://resurgo-virtax.vercel.app. No cluster is behind it, so it only has the recording and the saved runs. */
export const ONLINE = import.meta.env?.MODE === "online";
export const REPOSITORY = "https://github.com/Phantomcall/resurgo";
