import type { Live } from "../live/connection.ts";
import type { Recovery, Step } from "../live/contract.ts";
import { byHand, timings } from "../live/view.ts";
import { Mark } from "../parts/Mark.tsx";
import { to } from "../route.ts";
import { Words } from "../parts/Words.tsx";
import { list, reasonWords, stepWords } from "../words.ts";

const PARTS = [
  { id: "doubt", name: "Making sure it is dead", steps: ["suspected"] },
  { id: "power", name: "Making sure the old copy is off", steps: ["fencing"] },
  { id: "move", name: "Moving the machine", steps: ["choosing", "retiring", "restoring", "rerouting"] },
] as const satisfies { id: string; name: string; steps: Step[] }[];

const day = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit", second: "2-digit" });
const began = (r: Recovery) => Math.min(...r.steps.map((s) => s.at));

export function Recoveries({ live, missing }: { live: Live; missing: string | null }) {
  const now = Date.now() + live.clockAhead;
  const all = live.recoveries.filter((r) => r.steps.length > 0).sort((a, b) => began(b) - began(a));
  const failed = all.filter((r) => r.result === "failed"), back = all.filter((r) => r.result === "done");
  // A later recovery may have brought it back, and a machine that Lifeline doesn't know can't be missing.
  const missed = [...new Set(all.map((r) => r.machine))].filter((name) => { const r = all.find((r) => r.machine === name)!; return r.result === "failed" && r.from !== null; });
  const longest = Math.max(...all.map((r) => timings(r, now).total), 0.001);
  const head = !all.length ? "No recoveries yet."
    : failed.length ? `${failed.length} of ${all.length} ${all.length > 1 ? "recoveries" : "recovery"} failed.`
    : back.length === all.length ? (all.length > 1 ? `All ${all.length} recoveries worked.` : "One recovery, and it worked.")
    : "A recovery is running now.";
  return (
    <div className="book">
      <h1>{head}</h1>
      <p className="detail">
        {missing ? `There is no recovery called ${missing}. ` : ""}
        {all.length ? `Times count from the moment virtax calls a server dead, or from when someone asked for a restore by hand.${missed.length ? ` Still not back: ${list(missed)}.` : ""}`
          : live.link === "live" ? "When a server dies, each machine that Resurgo moves is listed here, step by step."
          : "This list comes from the cluster, and there is no contact with it now."}
      </p>
      {all.length > 0 && (
        <>
          <ul className="key">{PARTS.map((p) => <li key={p.id}><i data-part={p.id} />{p.name}</li>)}</ul>
          <table className="rows">
            <thead><tr><th>Machine</th><th>Result</th><th>Moved</th><th>When</th><th className="wide">Where the time went</th></tr></thead>
            <tbody>
              {all.map((r) => {
                const { total, steps } = timings(r, now);
                const stopped = steps.find((s) => s.state === "stopped");
                return (
                  <tr key={r.id} data-result={r.result}>
                    <th scope="row">{r.from ? <a href={to("recoveries", r.id)} aria-label={`Replay how ${r.machine} was moved`}>{r.machine}</a> : r.machine}</th>
                    <td data-mark={r.result === "failed" ? "bad" : "good"}>
                      <Mark kind={r.result === "done" ? "good" : r.result === "failed" ? "bad" : "wait"} />
                      {r.result === "done" ? `Back in ${total.toFixed(1)} s${byHand(r) ? ", by hand" : ""}` : r.result === "failed" ? "Not restored" : "Running now"}
                    </td>
                    <td>{r.to ? <><span className="whole">{r.from ?? "Unknown"}</span> to <span className="whole">{r.to}</span></> : r.from ? <>Still on <span className="whole">{r.from}</span></> : "Not found"}</td>
                    <td>{day.format(began(r))}</td>
                    <td className="wide">
                      {stopped ? <span className="stopped">{r.reason ? <Words text={`“${reasonWords(r.reason)}”`} /> : <>Stopped at “{stepWords(r, byHand(r))[stopped.step].toLowerCase()}”</>}</span> : (
                        <div className="time" style={{ width: `${(total / longest) * 100}%` }}>
                          {PARTS.map((p) => {
                            const took = steps.filter((s) => (p.steps as readonly Step[]).includes(s.step)).reduce((sum, s) => sum + (s.took ?? 0), 0);
                            return took > 0 && <i key={p.id} data-part={p.id} style={{ flexGrow: took }} title={`${p.name}: ${took.toFixed(2)} s`} />;
                          })}
                        </div>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </>
      )}
      <p className="next"><a className={all.length ? undefined : "button"} href={to("recording")}>Watch a recorded power cut from 26 December</a></p>
    </div>
  );
}
