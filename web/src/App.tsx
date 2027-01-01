import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { liveNow, useLive } from "./live/useLive.ts";
import { clusterNow } from "./live/view.ts";
import { Evidence } from "./pages/Evidence.tsx";
import { Overview } from "./pages/Overview.tsx";
import { Recoveries } from "./pages/Recoveries.tsx";
import { Replay } from "./pages/Replay.tsx";
import { Mark } from "./parts/Mark.tsx";
import { Sign } from "./parts/Sign.tsx";
import { useAway } from "./away.ts";
import { Stage } from "./cube/Stage.tsx";
import { useLight } from "./cube/useLight.ts";
import { ONLINE } from "./online.ts";
import { Playback } from "./playback.ts";
import { recording, script, together } from "./replay.ts";
import { to, useRoute } from "./route.ts";
import type { View } from "./cube/follow.ts";
import { age } from "./words.ts";

/** The pages and their names. The menu of a phone has room for two short words. */
const PLACES = ONLINE
  ? [["recording", "A power cut", "Power cut"], ["evidence", "Evidence", "Evidence"]] as const
  : [["overview", "Overview", "Overview"], ["recoveries", "Recoveries", "Recoveries"], ["evidence", "Evidence", "Evidence"]] as const;
const LESS = "(prefers-reduced-motion: reduce)";

function useStill() {
  const [still, set] = useState(() => (localStorage.getItem("still") ?? String(matchMedia(LESS).matches)) === "true");
  return [still, () => { localStorage.setItem("still", String(!still)); set(!still); }] as const;
}

export function App() {
  const route = useRoute(), live = useLive(), away = useAway();
  const [still, toggleStill] = useStill();
  const [light, toggleLight] = useLight(still);
  const [flat, setFlat] = useState(false);

  // A replay keeps the recovery it started with, even if contact with the cluster is lost meanwhile.
  const wanted = route.page === "recording" ? "recording" : route.page === "recoveries" ? route.id : null;
  const kept = useRef<{ id: string; playback: Playback } | null>(null);
  const group = wanted && wanted !== "recording" ? together(live.recoveries, wanted) : [];
  const over = group.length > 0 && group.every((r) => r.result !== "running");
  const playback = useMemo(() => {
    if (!wanted) return (kept.current = null);
    if (kept.current?.id === wanted) return kept.current.playback;
    const film = wanted === "recording" ? recording() : over ? script(group, { workers: live.status?.workers.map((w) => w.name), readyAt: live.readyAt }) : null;
    if (!film) return null;
    kept.current = { id: wanted, playback: new Playback(film) };
    const start = Number(new URLSearchParams(location.search).get("t"));
    if (import.meta.env.DEV && start) { kept.current.playback.seek(start); kept.current.playback.playing = false; }
    return kept.current.playback;
  }, [wanted, over]); // eslint-disable-line react-hooks/exhaustive-deps

  const down = !playback && (route.page === "recoveries" || route.page === "evidence");
  const read = useCallback((): View => {
    if (playback) return { live: playback.script.live(playback.t), now: playback.script.now(playback.t), ages: playback.script.ages, down };
    const news = liveNow();
    return { live: news, now: clusterNow(news, Date.now()), ages: true, down };
  }, [playback, down]);

  const place = route.page === "recording" && !ONLINE ? "recoveries" : route.page;
  useEffect(() => {
    document.title = `${playback ? "Replay" : PLACES.find(([p]) => p === place)![1]}, Resurgo`;
    scrollTo(0, 0);
  }, [place, wanted]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <div className="room" data-flat={flat || undefined} data-page={down ? "book" : "scene"}>
      <Stage subject={playback ? `replay ${wanted}` : "live"} read={read} tick={useCallback((dt: number) => playback?.tick(dt), [playback])} still={still} light={light} onFail={setFlat} />
      <header>
        <a className="name" href={to("overview")} aria-label={ONLINE ? "Resurgo, start" : "Resurgo, overview"}>Resurgo</a>
        {/* One line on a wide screen. On a phone it stands at the right edge, and makes room while you read on. */}
        <div className="menu" data-away={away || undefined}>
          <nav aria-label="Main">
            {PLACES.map(([page, name, short]) => <a key={page} href={to(page)} aria-current={place === page ? "page" : undefined}><Sign of={page} /><span className="more">{name}</span><span className="less">{short}</span></a>)}
          </nav>
          <div className="tools">
            {playback ? <span><Sign of="film" /><Mark kind="wait" />{wanted === "recording" ? "Recording" : "Replay"}</span>
              : route.page !== "evidence" && <Link live={live} />}
            <button type="button" className="plain" aria-label="Light mode" aria-pressed={light} onClick={toggleLight}><Sign of="light" /><Mark kind={light ? "good" : "none"} /><span>Light<span className="more">&nbsp;mode</span></span></button>
            <button type="button" className="plain" aria-label="Calm, less motion" aria-pressed={still} onClick={toggleStill}><Sign of="calm" /><Mark kind={still ? "good" : "none"} /><span className="more">Less motion</span><span className="less">Calm</span></button>
          </div>
        </div>
      </header>
      <main>
        {playback ? <Replay key={wanted} playback={playback} recorded={wanted === "recording"} />
          : route.page === "evidence" ? <Evidence id={route.id} />
          : route.page === "recoveries" ? <Recoveries live={live} missing={wanted && live.link === "live" && !group.length ? wanted : null} />
          : <Overview live={live} />}
      </main>
    </div>
  );
}

function Link({ live }: { live: ReturnType<typeof useLive> }) {
  if (live.link === "live") return <span><Mark kind="good" />Live</span>;
  if (live.link === "connecting") return <span><Mark kind="wait" />Connecting</span>;
  return <span data-mark="bad" title={live.problem ?? undefined}><Mark kind="bad" />{live.told ? "No news" : "No contact"}{live.heardAt !== null && <i className="more">&nbsp;for {age((Date.now() - live.heardAt) / 1000)}</i>}</span>;
}
