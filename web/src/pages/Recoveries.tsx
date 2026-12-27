import type { Live } from "../live/connection.ts";
import type { Recovery, Step } from "../live/contract.ts";
import { byHand, ending, lostMemory, needsPerson, newest, timings } from "../live/view.ts";
import { Mark } from "../parts/Mark.tsx";
import { to } from "../route.ts";
import { Words } from "../parts/Words.tsx";
import { list, reasonWords, stepWords } from "../words.ts";

const PARTS = [
  { id: "doubt", name: "Making sure it is dead", steps: ["suspected"] },
  { id: "power", name: "Making sure the old copy is off", steps: ["fencing"] },
  { id: "move", name: "Moving the machine", steps: ["choosing", "retiring", "restoring", "rerouting"] },
] as const satisfies { id: string; name: string; steps: Step[] }[];

const MARKS = { back: "good", running: "wait", failed: "bad", refused: "none", "called off": "none", restarted: "bad" } as const;
const WORDS = { running: "Running now", failed: "Not restored", refused: "Refused", "called off": "Called off", restarted: "Restarted, memory lost" } as const;

const day = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit", second: "2-digit" });
const began = (r: Recovery) => Math.min(...r.steps.map((s) => s.at));

export function Recoveries({ live, missing }: { live: Live; missing: string | null }) {
  const now = Date.now() + live.clockAhead;
  const all = live.recoveries.filter((r) => r.steps.length > 0).sort((a, b) => began(b) - began(a));
  // Where nothing was moved on purpose, or nothing was tried, there is neither a success nor a failure.
  const tried = all.filter((r) => ["running", "back", "failed"].includes(ending(r)));
  const failed = tried.filter((r) => ending(r) === "failed"), back = tried.filter((r) => ending(r) === "back");
  // A later recovery may have brought it back, and a machine that Lifeline doesn't know can't be missing.
  const names = [...new Set(all.map((r) => r.machine))], lost = names.filter((name) => lostMemory(name, all));
  const missed = names.filter((name) => { const r = newest(name, all); return r && ending(r) === "failed" && needsPerson(r) && r.from !== null; });
  const longest = Math.max(...all.map((r) => timings(r, now).total), 0.001);
  const head = !all.length ? "No recoveries yet."
    : !tried.length ? "Nothing was moved."
    : failed.length ? `${failed.length} of ${tried.length} ${tried.length > 1 ? "recoveries" : "recovery"} failed.`
    : back.length === tried.length ? (tried.length > 1 ? `All ${tried.length} recoveries worked.` : "One recovery, and it worked.")
    : "A recovery is running now.";
  return (
    <div className="book">
      <h1>{head}</h1>
      <p className="detail">
        {missing ? (all.some((r) => r.id === missing) ? "Nothing was tried then, so there is nothing to replay. " : `There is no recovery called ${missing}. `) : ""}
        {all.length ? `Times count from the moment virtax calls a server dead, or from when someone asked for a restore by hand.${missed.length ? ` Still not back: ${list(missed)}.` : ""}${lost.length ? ` Still without ${lost.length > 1 ? "their" : "its"} memory: ${list(lost)}.` : ""}`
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
                const stopped = steps.find((s) => s.state === "stopped"), how = ending(r), mark = MARKS[how];
                return (
                  <tr key={r.id} data-result={r.result}>
                    <th scope="row">{r.from && how !== "refused" && how !== "restarted" ? <a href={to("recoveries", r.id)} aria-label={`Replay how ${r.machine} was moved`}>{r.machine}</a> : r.machine}</th>
                    <td data-mark={mark}>
                      <Mark kind={mark} />
                      {how === "back" ? `Back in ${total.toFixed(1)} s${byHand(r) ? ", by hand" : ""}` : WORDS[how]}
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
