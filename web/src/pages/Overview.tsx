import { useEffect, useRef, useState } from "react";
import type { Live } from "../live/connection.ts";
import type { Machine, Worker } from "../live/contract.ts";
import { asItIs, blocked, clusterNow, ending, serverOf, timings } from "../live/view.ts";
import { Mark } from "../parts/Mark.tsx";
import { Steps } from "../parts/Steps.tsx";
import { Words } from "../parts/Words.tsx";
import { to } from "../route.ts";
import { type Story, machineWords, seconds, snapshotWords, tell, workerWords } from "../words.ts";

/** Some steps last a few hundredths of a second. A headline has to stay long enough to be read. */
function useReadable(story: Story): Story {
  const [shown, setShown] = useState(story);
  const changed = useRef(0);
  useEffect(() => {
    if (story.head === shown.head) return;
    const wait = performance.now() - changed.current > 1000 ? 0 : 400;
    const timer = setTimeout(() => { changed.current = performance.now(); setShown(story); }, wait);
    return () => clearTimeout(timer);
  }, [story.head]); // eslint-disable-line react-hooks/exhaustive-deps
  return story.head === shown.head ? story : { ...shown, show: story.show };
}

export function Said({ story }: { story: Pick<Story, "head" | "detail" | "next" | "command" | "reason"> }) {
  return (
    <div role="status">
      <h1 key={story.head}><Words text={story.head} /></h1>
      {story.detail && story.detail.split("\n").map((text, n) => <p key={n} className="detail"><Words text={text} /></p>)}
      {story.next && <p className="detail"><Words text={story.next} /></p>}
      {story.command && <Command text={story.command} />}
      {story.reason && <p className="reason">Resurgo’s log says: <Words text={story.reason} /></p>}
    </div>
  );
}
function Command({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 2000);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <p className="command">
      <code>{text}</code>
      <button type="button" onClick={() => void navigator.clipboard.writeText(text).then(() => setCopied(true))}>{copied ? "Copied" : "Copy"}</button>
    </p>
  );
}

export function Overview({ live }: { live: Live }) {
  const [, again] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => again((n) => n + 1), 200);
    return () => clearInterval(timer);
  }, []);
  const now = clusterNow(live, Date.now());
  const story = useReadable(tell(live, now));
  const last = story.last;
  return (
    <>
      <div className="says">
        <Said story={story} />
        {story.show && <Steps recovery={story.show} now={now} />}
        {story.offer === "recording" && <p className="next"><a className="button" href={to("recording")}>Watch a recorded power cut</a></p>}
        {story.offer === "replay" && last && <p className="next"><a className="button" href={to("recoveries", last.id)}>Watch it again, slowly</a></p>}
        {!story.show && last && live.link === "live" && (
          <p className="next quiet">
            Last recovery: <a href={to("recoveries", last.id)}>{last.machine}, {last.result === "done" ? seconds(timings(last, now).total) : ending(last) === "called off" ? "called off" : "not restored"}</a>
          </p>
        )}
      </div>
      {live.status && <Table live={live} now={now} />}
    </>
  );
}

/** The list of servers. The cube shows how things are, and this says where. It is also all there is for screen readers and browsers that can't draw. */
export function Table({ live, now, ages }: { live: Live; now: number; ages?: boolean }) {
  const { machines, workers } = live.status!, lost = live.link !== "live";
  const unknown = { mark: "wait" as const, text: "Not known" };
  // During a recovery it is on no server for a moment. Its row stays where it was, and doesn't jump there and back.
  const home = (m: Machine) => (m.state === "recovering" ? serverOf(m, live.recoveries) : m.worker);
  const on = (w: Worker) => ({ name: w.name, words: lost ? unknown : workerWords(w, live), w: asItIs(w, live), mine: machines.filter((m) => home(m) === w.name) });
  const homeless = machines.filter((m) => home(m) === null), none = (name: string, mine: Machine[]) => (mine.length ? [{ name, words: null, w: undefined, mine }] : []);
  const servers = [...workers.map(on), ...none("On no server", homeless.filter((m) => !blocked(m))), ...none("Server not known", homeless.filter(blocked))];
  return (
    <section className="table" aria-label="Servers and machines">
      {servers.map(({ name, words, w, mine }) => (
        <table key={name}>
          <caption><b>{name}</b>{words && <span data-mark={words.mark}><Mark kind={words.mark} />{words.text}</span>}</caption>
          <thead><tr>{["Machine", "State", "Newest snapshot"].map((name) => <th key={name}><span className="unseen">{name}</span></th>)}</tr></thead>
          <tbody>
            {mine.length === 0 && <tr className="none"><td colSpan={3}>No machines here</td></tr>}
            {mine.map((m) => {
              const state = lost ? unknown : machineWords(m, w, false, live.recoveries), old = lost ? unknown : snapshotWords(m, now, w, live.recoveries, ages);
              return <tr key={m.name}><th scope="row">{m.name}</th><td data-mark={state.mark}><Mark kind={state.mark} />{state.text}</td><td>{old?.text ?? "No snapshot"}</td></tr>;
            })}
          </tbody>
        </table>
      ))}
    </section>
  );
}
