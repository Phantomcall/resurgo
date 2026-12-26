/** The words on the screen, worked out from the API's answers. No layout and no colour here. */
import type { Live } from "./live/connection.ts";
import type { Machine, Recovery, Step, Worker } from "./live/contract.ts";
import { showing, snapshotAge, timings } from "./live/view.ts";

/** Snapshots come every 5 seconds and take under one to be ready. Later than this, something is wrong. */
export const LATE = 8;
const RECENT = 10 * 60_000;
const JUST_BACK = 60_000;

export type Mark = "good" | "wait" | "bad" | "none";
export type Said = { mark: Mark; text: string };

export const list = (names: string[], most = 3) =>
  names.length > most ? `${names.length} machines`
  : names.length < 2 ? (names[0] ?? "")
  : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`;
export const seconds = (s: number) => `${s.toFixed(1)} seconds`;
export function age(s: number) {
  if (s < 60) return `${Math.floor(s)} s`;
  if (s < 3600) return `${Math.floor(s / 60)} min`;
  return s < 172_800 ? `${Math.floor(s / 3600)} h` : `${Math.floor(s / 86_400)} days`;
}

const endOf = (r: Recovery) => Math.max(...r.steps.map((s) => s.at));

export const stepWords = (r: Pick<Recovery, "machine" | "from" | "to">): Record<Step, string> => ({
  suspected: `virtax says ${r.from} is dead`,
  fencing: "Cut its power and check it is off",
  choosing: "Pick the newest snapshot",
  retiring: "Copy its disk, remove the old record",
  restoring: `Start ${r.machine} on ${r.to ?? "a healthy server"}`,
  rerouting: "Send its traffic there",
  done: `${r.machine} answers`,
});

export function workerWords(w: Worker): Said {
  if (w.health === "alive") return { mark: "good", text: "Running" };
  return { mark: "bad", text: w.power === "off" ? "Dead, power off" : w.power === "on" ? "Dead, power still on" : "Dead, power not confirmed" };
}
export function machineWords(m: Machine, worker: Worker | undefined, starting: boolean): Said {
  if (starting) return { mark: "wait", text: "Starting" };
  if (m.state === "failed") return { mark: "bad", text: "Not restored" };
  if (m.state === "recovering") return { mark: "wait", text: "Recovering" };
  const down = worker?.health === "dead";
  if (m.state === "unprotected") return down ? { mark: "bad", text: "Down, no snapshot" } : { mark: "none", text: "Not protected" };
  if (down) return { mark: "bad", text: "Down" };
  if (m.last_ready_at === null) return { mark: "wait", text: "No snapshot yet" };
  if (m.warning) return { mark: "wait", text: "Protected, with a warning" };
  return { mark: "good", text: m.strict ? "Protected, strict" : "Protected" };
}
/** A machine that has just come back gets the usual time to take its first new snapshot. */
export function isLate(m: Machine, now: number, recoveries: Recovery[]) {
  if (m.state !== "protected" || m.last_ready_at === null) return false;
  const back = recoveries.filter((r) => r.machine === m.name && r.result === "done" && r.steps.length > 0).map(endOf);
  return now - Math.max(m.last_ready_at, ...back) > LATE * 1000;
}
export function snapshotWords(m: Machine, now: number, worker: Worker | undefined, recoveries: Recovery[]): Said | null {
  const old = snapshotAge(m, now);
  if (old === null) return null;
  const late = worker?.health !== "dead" && isLate(m, now, recoveries);
  return { mark: late ? "wait" : "none", text: `Snapshot ${age(old)} old${late ? ", late" : ""}` };
}

export type Story = {
  tone: "calm" | "alarm" | "back";
  head: string;
  /** Text between backticks is a command. */
  detail: string;
  command?: string;
  /** The recovery whose steps belong under the headline. */
  show: Recovery | null;
  /** Otherwise the latest one, for a link. */
  last: Recovery | null;
  offer: "recording" | "replay" | null;
};

const stoppedAt = (r: Recovery): Step | null => timings(r, 0).steps.find((s) => s.state === "stopped")?.step ?? null;

function whyNot(r: Recovery | undefined, machine: string): string {
  const step = r && stoppedAt(r);
  switch (step) {
    case "suspected":
    case "fencing": return `${r!.from} could not be confirmed off, so the old copy may still be running, and two copies could damage its data. Switch ${r!.from} off yourself, then run this on ctl-0:`;
    case "choosing": return "There was no ready snapshot, or no healthy server had room. Free some room, then run this on ctl-0:";
    case "retiring": return "Its old record could not be removed, so it might have started twice. Check virtax, then run this on ctl-0:";
    case "restoring": return "None of its snapshots would start on a healthy server. To try again, run this on ctl-0:";
    case "rerouting": return `It started${r!.to ? ` on ${r!.to}` : ""}, but it didn’t answer there. Check ${machine} itself, or start it again with this on ctl-0:`;
    default: return "Resurgo stopped before it was back. To try again, run this on ctl-0:";
  }
}

export function tell(live: Live, now: number, thisComputer = Date.now()): Story {
  const past = live.recoveries.filter((r) => r.steps.length > 0);
  const last = showing(past.filter((r) => r.result !== "running"))[0] ?? null;
  const base = { show: null, last, offer: null } as const;

  if (live.link === "lost" && live.unreadable) {
    return { ...base, tone: "alarm", head: "Can’t read Resurgo’s answers.", detail: `${live.problem} The status API and this page don’t agree, so one of them needs a fix.`, offer: live.status ? null : "recording" };
  }
  if (!live.status) {
    if (live.link !== "lost") return { ...base, tone: "calm", head: "Connecting to Resurgo.", detail: "" };
    return {
      ...base, tone: "alarm", offer: "recording", head: "Can’t reach Resurgo.",
      detail: "Its status API only listens inside ctl-0. Open a tunnel with this command, and the page connects by itself:",
      command: "ssh -L 7600:127.0.0.1:7600 ctl-0",
    };
  }
  if (live.link === "lost") {
    return {
      ...base, tone: "alarm", head: "Lost contact with Resurgo.",
      detail: `This is how things stood ${age((thisComputer - (live.heardAt ?? thisComputer)) / 1000)} ago. Resurgo may still be protecting your machines. To check, run this on ctl-0:`,
      command: "resurgo status",
    };
  }

  const { machines, workers } = live.status;
  const worker = (name: string) => workers.find((w) => w.name === name);
  const dead = workers.filter((w) => w.health === "dead");
  const covered = machines.filter((m) => m.state !== "unprotected");
  const running = showing(past).filter((r) => r.result === "running");

  if (running.length) {
    const names = [...new Set(running.map((r) => r.machine))];
    const from = [...new Set(running.map((r) => r.from))];
    const who = list(from), are = from.length > 1 ? "are" : "is";
    const reached = (step: Step) => running.some((r) => r.steps.some((s) => s.step === step));
    const show = running[0]!;
    if (reached("choosing")) {
      const to = [...new Set(running.flatMap((r) => r.to ?? []))];
      return {
        ...base, tone: "alarm", show, head: `Bringing ${list(names)} back.`,
        detail: `${who} ${are} off for certain, so ${names.length > 1 ? "their copies" : "the copy"} in the pool can start on ${to.length ? list(to) : "a healthy server"}.`,
      };
    }
    if (reached("fencing")) {
      return {
        ...base, tone: "alarm", show, head: `${who} ${are} dead.`,
        detail: `Resurgo cuts ${from.length > 1 ? "their" : "its"} power before it moves ${list(names)}. Two copies running at once could damage ${names.length > 1 ? "their" : "its"} data.`,
      };
    }
    return {
      ...base, tone: "alarm", show, head: `${who} ${from.length > 1 ? "look" : "looks"} dead.`,
      detail: "virtax has given up on it. Resurgo checks again after 2 seconds, so that a short hiccup doesn’t move anything.",
    };
  }

  const failed = machines.filter((m) => m.state === "failed");
  if (failed.length) {
    const names = failed.map((m) => m.name);
    const why = past.filter((r) => r.result === "failed" && r.machine === names[0]).sort((a, b) => endOf(b) - endOf(a))[0];
    return {
      ...base, tone: "alarm", show: why ?? null, head: `${list(names)} ${names.length > 1 ? "were" : "was"} not restored.`,
      detail: whyNot(why, names[0]!), command: `resurgo restore ${names[0]}`,
    };
  }

  if (dead.length === workers.length && workers.length > 0) {
    return {
      ...base, tone: "alarm", head: workers.length > 1 ? "Every server looks dead." : `${workers[0]!.name} looks dead.`,
      detail: "Resurgo won’t cut any power, because the fault is more likely in the network or in virtax itself. Check those first.",
    };
  }
  const stranded = covered.filter((m) => worker(m.worker)?.health === "dead").map((m) => m.name);
  if (stranded.length) {
    const from = list(dead.map((w) => w.name));
    return { ...base, tone: "alarm", head: `${from} ${dead.length > 1 ? "are" : "is"} dead.`, detail: `${list(stranded)} ${stranded.length > 1 ? "are" : "is"} still there. Resurgo hasn’t started moving ${stranded.length > 1 ? "them" : "it"} yet.` };
  }

  if (last?.result === "done" && now - endOf(last) < (dead.length ? JUST_BACK : RECENT)) {
    const near = past.filter((r) => r.result === "done" && r.from === last.from && Math.abs(endOf(r) - endOf(last)) < JUST_BACK);
    const names = [...new Set(near.map((r) => r.machine))].sort();
    const total = Math.max(...near.map((r) => timings(r, now).total));
    const strict = machines.find((m) => m.name === last.machine)?.strict;
    const many = names.length > 1;
    return {
      ...base, tone: "back", show: last, offer: "replay",
      head: many ? `${list(names)} are back, with their memory.` : `${names[0]} is back, with its memory.`,
      detail: `${many ? "They" : "It"} answered on ${list([...new Set(near.flatMap((r) => r.to ?? []))])} ${seconds(total)} after virtax gave up on ${last.from}. `
        + (strict && !many ? "Replies that no snapshot covered were dropped, so clients send those writes again." : `Anything ${many ? "they" : "it"} did after ${many ? "their" : "its"} last snapshot is gone.`),
    };
  }

  const warned = covered.filter((m) => m.warning);
  if (warned.length) return { ...base, tone: "calm", head: `${list(warned.map((m) => m.name))} ${warned.length > 1 ? "need" : "needs"} a look.`, detail: warned.map((m) => m.warning).join(" ") };

  const late = covered.filter((m) => isLate(m, now, past));
  if (late.length) {
    const on = [...new Set(late.map((m) => m.worker))];
    return {
      ...base, tone: "calm", head: late.length > 1 ? `Snapshots of ${list(late.map((m) => m.name))} are late.` : `${late[0]!.name}’s next snapshot is late.`,
      detail: `They come every 5 seconds. virtax still calls ${list(on)} alive.`,
    };
  }
  if (!covered.length) {
    return {
      ...base, tone: "calm", head: "Nothing is protected yet.",
      detail: machines.length
        ? `${list(machines.map((m) => m.name))} ${machines.length > 1 ? "have" : "has"} no reflection in the pool, so ${machines.length > 1 ? "they" : "it"} can’t be brought back. Add this label to a machine, and its first snapshot appears within 10 seconds:`
        : "Start a machine with this label, and its first snapshot appears within 10 seconds:",
      command: "resurgo/protect=true",
    };
  }
  const alive = workers.filter((w) => w.health === "alive");
  if (dead.length && alive.length === 1) {
    return { ...base, tone: "calm", head: "Running on one server.", detail: `${list(dead.map((w) => w.name))} ${dead.length > 1 ? "are" : "is"} still down. Until another server is up, nothing can take over if ${alive[0]!.name} dies.` };
  }
  const bare = machines.filter((m) => m.state === "unprotected").map((m) => m.name);
  const kept = covered.filter((m) => m.last_ready_at !== null).map((m) => m.name);
  const waiting = covered.filter((m) => m.last_ready_at === null).map((m) => m.name);
  return {
    ...base, tone: "calm", head: "Everything is running.",
    detail: [
      kept.length ? `${list(kept)} ${kept.length > 1 ? "each have" : "has"} a copy in the pool.` : "",
      waiting.length ? `${list(waiting)} ${waiting.length > 1 ? "are" : "is"} waiting for a first snapshot.` : "",
      bare.length ? `${list(bare)} ${bare.length > 1 ? "have" : "has"} none, so ${bare.length > 1 ? "they" : "it"} can’t be brought back.` : "",
    ].filter(Boolean).join(" "),
  };
}
