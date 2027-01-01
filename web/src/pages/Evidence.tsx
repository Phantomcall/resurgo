import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { STEPS } from "../live/contract.ts";
import { type Evidence as Saved, type Outcome, type Run, loadEvidence, worstFirst } from "../live/evidence.ts";
import { ONLINE, REPOSITORY } from "../online.ts";
import { Mark } from "../parts/Mark.tsx";
import { to } from "../route.ts";
import { list, stepWords } from "../words.ts";

/** Word for word from the PRD. */
const PROMISES = [
  { name: "Bounded loss", text: "Every write confirmed before the restored snapshot began is still there." },
  { name: "No holes", text: "If a write confirmed by the old copy survived, all of that client’s earlier ones did too." },
  { name: "One copy", text: "The old and new copies never both accept writes." },
  { name: "Automatic return", text: "The service answers again without human help, within 30 seconds of the failure." },
  { name: "Strict mode", text: "No confirmed write is ever lost when a worker dies." },
];
const GROUPS = [
  { name: "Power cut", many: "power cuts", is: (r: Run) => r.fault === "power" && !r.strict },
  { name: "Network cut", many: "network cuts", is: (r: Run) => r.fault === "network" && !r.strict },
  { name: "Paused virtax", many: "pauses of virtax", is: (r: Run) => r.fault === "pause" && !r.strict },
  { name: "Strict mode", many: "faults in strict mode", is: (r: Run) => r.strict },
];
const PAGE = 10; // runs in the list at a time
const GLYPHS = [..."アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモラリルレロワ"];
const words: Record<Outcome, string> = { pass: "Passed", fail: "Failed", not_run: "Not checked" };
const kind = (o: Outcome) => (o === "pass" ? "good" : o === "fail" ? "bad" : "none");
const day = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
const long = new Intl.DateTimeFormat("en-GB", { weekday: "long", day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" });
/** Rounded up, as Quorum does in its reasons, so that no time looks shorter than it was. */
const secs = (ms: number) => `${(Math.ceil(ms / 100) / 10).toFixed(1)} s`;
const lost = (r: Run) => (r.data_lost_ms === null ? "Not known" : r.data_lost_ms ? secs(r.data_lost_ms) : "None");
const capital = (s: string) => s[0]!.toUpperCase() + s.slice(1);
const what = (r: Run) => GROUPS.find((g) => g.is(r))!.name.toLowerCase() + (r.strict ? `, ${r.fault === "pause" ? "paused virtax" : `${r.fault} cut`}` : "");

type Loaded = { saved: Saved | null; problem: string | null; madeUp: boolean };
function useEvidence(): Loaded {
  const [loaded, set] = useState<Loaded>({ saved: null, problem: null, madeUp: false });
  useEffect(() => {
    let over = false;
    const show = (l: Loaded) => { if (!over) set(l); };
    // Only while developing: `?sample` fills the page with made-up runs, and says so.
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("sample")) {
      void import("../../dev/evidence.ts").then((m) => show({ saved: m.madeUp(), problem: null, madeUp: true }));
    } else {
      loadEvidence().then((saved) => show({ saved, problem: null, madeUp: false }), (e: Error) => show({ saved: null, problem: e.message, madeUp: false }));
    }
    return () => { over = true; };
  }, []);
  return loaded;
}

export function Evidence({ id }: { id: string | null }) {
  const { saved, problem, madeUp } = useEvidence();
  const [onlyFailed, setOnlyFailed] = useState(false);
  const [turned, turn] = useState<{ about: string; page: number } | null>(null);
  const listed = useRef<HTMLElement>(null);
  const runs = useMemo(() => worstFirst(saved?.runs ?? []), [saved]);
  if (problem) return <div className="book"><h1>No saved runs here.</h1><p className="detail">{problem}</p></div>;
  if (!saved) return <div className="book" aria-busy="true" />;

  const counted = runs.filter((r) => r.counted), early = runs.filter((r) => !r.counted), failed = counted.filter((r) => r.result === "fail");
  const made = GROUPS.map((g) => ({ ...g, runs: counted.filter(g.is) })).filter((g) => g.runs.length);
  const chosen = runs.find((r) => r.run === id) ?? counted[0] ?? runs[0];
  const start = long.format(saved.counted_from);
  // The list opens where the chosen run is. Turning the page counts until another run is chosen.
  const shown = onlyFailed ? runs.filter((r) => r.result === "fail") : runs, pages = Math.ceil(shown.length / PAGE), about = `${chosen?.run} ${onlyFailed}`;
  const page = turned?.about === about ? turned.page : Math.max(0, Math.floor(shown.indexOf(chosen!) / PAGE)), first = page * PAGE;
  const go = (to: number) => { turn({ about, page: to }); if (listed.current!.getBoundingClientRect().top < 0) listed.current!.scrollIntoView(); };
  return (
    <div className="book">
      {madeUp && <p className="madeup"><Mark kind="wait" />These runs are made up, to work on the design. They are not results.</p>}
      <h1>
        {!counted.length ? "No counted runs yet."
          : failed.length ? `${failed.length} of ${counted.length} runs failed.`
          : counted.length > 1 ? `${counted.length} runs. Every promise held.` : "One run. Every promise held."}
      </h1>
      <p className="detail">
        {counted.length
          ? `Quorum broke a server on purpose, then checked what survived: ${list(made.map((g) => `${g.runs.length} ${g.many}`), 9)}.`
          : `Quorum breaks a server on purpose, then checks five promises. Runs count from ${start}, when the code stops changing.`}
        {early.length > 0 && ` ${early.length} earlier ${early.length > 1 ? "runs are" : "run is"} shown, but not counted.`}
      </p>
      {runs.length > 0
        ? <Wall groups={[...made, ...(early.length ? [{ name: "Not counted", runs: early, thin: made.length > 0 }] : [])]} counted={counted} chosen={chosen?.run ?? ""} />
        : <dl className="promises">{PROMISES.map((p) => <div key={p.name}><dt>{p.name}</dt><dd>{p.text}</dd></div>)}</dl>}
      {chosen && <Detail run={chosen} />}
      {runs.length > 0 && (
        <section ref={listed}>
          <div className="bar">
            <h2>Every saved run</h2>
            <label><input type="checkbox" checked={onlyFailed} onChange={(e) => setOnlyFailed(e.target.checked)} />Only failed runs</label>
          </div>
          <table className="rows runs">
            <thead><tr><th>Run</th><th>Result</th><th>What was broken</th><th>Answered again</th><th>Data lost</th><th>When</th></tr></thead>
            <tbody>
              {shown.slice(first, first + PAGE).map((r) => (
                <tr key={r.run} data-result={r.result} aria-current={r === chosen || undefined}>
                  <th scope="row"><a href={to("evidence", r.run)}>{r.run}</a></th>
                  <td data-mark={kind(r.result)}><Mark kind={kind(r.result)} />{words[r.result]}{r.counted ? "" : ", not counted"}</td>
                  <td>{capital(what(r))}</td>
                  <td>{r.first_good_answer_ms === null ? "Never" : `After ${secs(r.first_good_answer_ms)}`}</td>
                  <td>{lost(r)}</td>
                  <td>{day.format(r.fault_at)}</td>
                </tr>
              ))}
              {!shown.length && <tr><td colSpan={6}>No run failed.</td></tr>}
            </tbody>
          </table>
          {pages > 1 && (
            <div className="pages" role="group" aria-label="Pages of the list">
              <button type="button" disabled={!page} onClick={() => go(page - 1)}>Previous</button>
              <p aria-live="polite">{first + 1} to {Math.min(first + PAGE, shown.length)} of {shown.length}</p>
              <button type="button" disabled={page === pages - 1} onClick={() => go(page + 1)}>Next</button>
            </div>
          )}
        </section>
      )}
      {saved.broken_off && (
        <div className="broke">
          <p>{saved.broken_off.length > 1 ? `${saved.broken_off.length} runs broke off, so they have no verdict and don’t count.` : "One run broke off, so it has no verdict and doesn’t count."}</p>
          <ul>{saved.broken_off.map((b) => <li key={b.run}><b>{b.run}</b><span>{capital(b.why)}</span></li>)}</ul>
        </div>
      )}
    </div>
  );
}

/** Every run is a column of windows, one window per promise. A dark or red window is easy to spot from across the room. A failed run also has a red line below it, because it can fail with every promise kept. Runs that don't count are thin, so that the others get the room. */
function Wall({ groups, counted, chosen }: { groups: { name: string; runs: Run[]; thin?: boolean }[]; counted: Run[]; chosen: string }) {
  const wall = useRef<HTMLDivElement>(null);
  const order = groups.flatMap((g) => g.runs);
  const move = (e: KeyboardEvent) => {
    const step = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = order[(order.findIndex((r) => r.run === chosen) + step + order.length) % order.length]!;
    history.replaceState(null, "", to("evidence", next.run));
    dispatchEvent(new HashChangeEvent("hashchange"));
    requestAnimationFrame(() => wall.current?.querySelector<HTMLElement>("[aria-current]")?.focus());
  };
  return (
    <div className="wall">
      <ul className="names">
        {PROMISES.map((p, n) => {
          const checked = counted.filter((r) => r.promises[n] !== "not_run"), held = checked.filter((r) => r.promises[n] === "pass").length;
          return (
            <li key={p.name} data-mark={held < checked.length ? "bad" : undefined}>
              <b>{p.name}</b><span>{checked.length ? `held in ${held} of ${checked.length}` : "not checked yet"}</span>
              <p>{p.text}</p>
            </li>
          );
        })}
      </ul>
      <div className="groups" ref={wall} role="group" aria-label="Runs. Use the left and right arrow keys to move between them." onKeyDown={move}>
        {groups.map((g) => (
          <div key={g.name} style={{ flexGrow: g.runs.length * (g.thin ? 0.4 : 1) }}>
            <div className="columns">
              {g.runs.map((r, c) => (
                <a key={r.run} href={to("evidence", r.run)} tabIndex={r.run === chosen ? 0 : -1} aria-current={r.run === chosen || undefined} data-result={r.result} title={`${r.run}: ${words[r.result].toLowerCase()}`}
                  aria-label={`${r.run}, ${what(r)}, ${words[r.result].toLowerCase()}`}>
                  {r.promises.map((o, n) => <i key={n} data-outcome={o}>{o === "pass" ? GLYPHS[(r.seed * 7 + c * 3 + n * 11) % GLYPHS.length] : o === "fail" ? <Mark kind="bad" /> : null}</i>)}
                </a>
              ))}
            </div>
            <p>{g.name}</p>
          </div>
        ))}
      </div>
    </div>
  );
}

function Detail({ run }: { run: Run }) {
  const broken = run.promises.filter((o) => o === "fail").length;
  // A run that was saved without reasons only shows what it broke. Promise 5 says nothing when strict mode was off.
  const found = PROMISES.map((p, n) => ({ ...p, outcome: run.promises[n]!, reason: run.reasons[n] ?? null }))
    .filter((p, n) => p.outcome === "fail" || (p.reason !== null && (n < 4 || run.strict)));
  return (
    <section className="run" aria-live="polite">
      <h2>{run.run}: {broken ? `broke ${broken > 1 ? `${broken} promises` : "a promise"}` : run.strange.length ? "the service’s log is damaged" : run.result === "pass" ? "every promise held" : words[run.result].toLowerCase()}{run.counted ? "" : ", not counted"}</h2>
      {found.length + run.strange.length > 0 && (
        <ul className="found">
          {found.map((p) => <li key={p.name}><Mark kind={kind(p.outcome)} /><b>{p.name}<span className="unseen"> {words[p.outcome].toLowerCase()}</span></b><span>{p.reason ?? p.text}</span></li>)}
          {run.strange.map((s) => <li key={s}><Mark kind="bad" /><b>Damaged log</b><span>{s}</span></li>)}
        </ul>
      )}
      <dl>
        <div><dt>What was broken</dt><dd>{capital(what(run))}</dd></div>
        <div><dt>Answered again</dt><dd>{run.first_good_answer_ms === null ? "Never" : `After ${secs(run.first_good_answer_ms)}`}</dd></div>
        <div><dt>Confirmed a write again</dt><dd>{run.first_confirmed_write_ms === null ? "Never" : `After ${secs(run.first_confirmed_write_ms)}`}</dd></div>
        <div><dt>Recent data lost</dt><dd>{lost(run)}</dd></div>
        <div><dt>Writes confirmed</dt><dd>{run.writes_confirmed.toLocaleString("en-GB")}</dd></div>
        <div><dt>Seed and commit</dt><dd>{run.seed}, <code>{run.commit.slice(0, 7)}</code></dd></div>
        <div><dt>Saved in</dt><dd>{ONLINE ? <a href={`${REPOSITORY}/tree/main/results/${run.run}`}><code>results/{run.run}/</code></a> : <code>results/{run.run}/</code>}</dd></div>
      </dl>
      <Timeline run={run} />
    </section>
  );
}

/** From the fault to the first good answer, to scale. Short steps sit close together, so their words go in a list. */
function Timeline({ run }: { run: Run }) {
  if (!run.timeline) return <p className="quiet">No recovery was saved for this run, so there is no timeline.</p>;
  const { from, to: there, steps } = run.timeline, server = from ?? "The server", answered = run.first_good_answer_ms;
  // Quorum names each run's machine after the run, and that name says nothing here.
  const own = run.timeline.machine === run.run, machine = own ? "the machine" : run.timeline.machine, first = own ? "The machine" : machine;
  const text = stepWords({ machine, from, to: there });
  // Lifeline's "done" is its own word for it. Quorum's first good answer is measured, so that one is shown, if there is one.
  const known = STEPS.flatMap((s) => steps.filter((x) => x.step === s && (s !== "done" || answered === null)));
  const rows = known.map((s) => ({ ms: s.after_ms, text: s.step === "done" ? `Lifeline says ${machine} is back` : text[s.step] }));
  if (answered !== null) rows.push({ ms: answered, text: `${first} answers` });
  rows.sort((a, b) => a.ms - b.ms);
  const end = Math.max(answered ?? 0, ...known.map((s) => s.after_ms), 1), at = (ms: number) => `${(ms / end) * 100}%`;
  const part = (n: number) => { const s = known[n]!.step; return s === "suspected" ? "doubt" : s === "fencing" ? "power" : "move"; };
  return (
    <div className="line">
      <div className="scale" aria-hidden="true">
        <i data-part="unseen" style={{ left: 0, width: at(known[0]?.after_ms ?? end) }} />
        {known.map((s, n) => s.step !== "done" && <i key={s.step} data-part={part(n)} style={{ left: at(s.after_ms), width: `calc(${at((known[n + 1]?.after_ms ?? end) - s.after_ms)} + 1px)` }} />)}
      </div>
      <ol className="steps">
        <li><span>0.00 s</span><span>{{ power: `${server} loses power`, network: `${server} loses its network`, pause: `virtax is paused on ${from ?? "the server"}` }[run.fault]}</span></li>
        {rows.map((r) => <li key={r.text}><span>{(r.ms / 1000).toFixed(2)} s</span><span>{r.text}</span></li>)}
        {answered === null && <li data-state="stopped"><span /><span>{first} never answered again<em><Mark kind="bad" />Stopped here</em></span></li>}
      </ol>
    </div>
  );
}
