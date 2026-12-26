import { useSyncExternalStore } from "react";
import { Steps } from "../parts/Steps.tsx";
import type { Playback } from "../playback.ts";
import { to } from "../route.ts";
import { tell } from "../words.ts";
import { Said } from "./Overview.tsx";

export function Replay({ playback, recorded }: { playback: Playback; recorded: boolean }) {
  useSyncExternalStore(playback.subscribe, playback.snapshot);
  const { script, t } = playback, live = script.live(t), now = script.now(t);
  const story = tell(live, now, now), ended = !playback.playing && t >= script.length;
  return (
    <>
      <div className="says">
        <Said story={{ head: story.head, detail: story.detail }} />
        {/* Kept in place from the start, so the page doesn't move when the first step arrives. */}
        <Steps recovery={live.recoveries.find((r) => r.id === script.recovery.id) ?? { ...script.recovery, steps: [], result: "running", to: null }} now={now} />
      </div>
      <div className="player">
        <button type="button" className="button" onClick={() => playback.toggle()}>{playback.playing ? "Pause" : ended ? "Play again" : "Play"}</button>
        <div className="track">
          <input type="range" min={0} max={script.length} step={0.05} value={t} aria-label="Move through the replay"
            aria-valuetext={`${Math.round(t)} of ${Math.round(script.length)} seconds`} onChange={(e) => playback.seek(Number(e.target.value))} />
          {script.marks.map((m, n) => <i key={n} style={{ left: `calc(4px + ${m / script.length} * (100% - 8px))` }} />)}
        </div>
        <p>
          {recorded
            ? "A real power cut from 26 December, slowed down. Our test script did the recovery. The step times come from its log, except the power-off: that is the script’s fixed 2 s wait. Only shop was in the test: the other machines are here for company."
            : "Slowed down so you can follow it. The step times are real."}
          {" "}<a href={to("recoveries")}>All recoveries</a>
        </p>
      </div>
    </>
  );
}
