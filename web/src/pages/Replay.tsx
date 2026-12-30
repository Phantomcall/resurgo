import { useSyncExternalStore } from "react";
import { Steps } from "../parts/Steps.tsx";
import { ONLINE, REPOSITORY } from "../online.ts";
import type { Playback } from "../playback.ts";
import { to } from "../route.ts";
import { tell } from "../words.ts";
import { Said, Table } from "./Overview.tsx";

export function Replay({ playback, recorded }: { playback: Playback; recorded: boolean }) {
  useSyncExternalStore(playback.subscribe, playback.snapshot);
  const { script, t } = playback, live = script.live(t), now = script.now(t);
  // What to do about a failure belongs on the live page: here it is history.
  const { head, detail, reason } = tell(live, now, now, script.ages);
  const ended = !playback.playing && t >= script.length;
  return (
    <>
      <div className="says">
        <Said story={{ head, detail, reason }} />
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
          {ONLINE
            ? "When a virtax server dies, Resurgo brings its machines back on another one, with their memory. This is a real power cut from 30 December, slowed down. In truth, shop answered again 1.1 seconds after the cut."
            : recorded
            ? "A real power cut from 30 December, slowed down. Resurgo noticed it and moved shop by itself. In truth, shop answered again 1.1 seconds after the cut. The step times are Resurgo’s own records."
            : "Slowed down so you can follow it. The step times are real."}
          {" "}{ONLINE ? <a href={REPOSITORY}>Run it yourself</a> : <a href={to("recoveries")}>All recoveries</a>}
        </p>
      </div>
      <Table live={live} now={now} ages={script.ages} />
    </>
  );
}
