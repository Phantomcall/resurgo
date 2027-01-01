/** The words on the screen, worked out from the API's answers. No layout and no colour here. */
import type { Live } from "./live/connection.ts";
import type { Machine, Recovery, Step, Worker } from "./live/contract.ts";
import { asItIs, blocked, byHand, ending, isOff, lostMemory, lostPower, showing, silentFor, snapshotAge, switchedOn, targetDied, timings } from "./live/view.ts";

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

/** Strict mode: what became of the writes that came after the restored snapshot. */
export function again(heard: Recovery["heard"]) {
  if (!heard) return "Strict mode was on, so nothing that a client was told is lost.";
  const { writes, differed } = heard;
  if (writes === 0) return "Nothing was written after its last snapshot, so nothing is lost.";
  const told = `It was told again ${writes === 1 ? "the one write" : `all ${writes.toLocaleString("en-US")} writes`} after its last snapshot`;
  return differed === 0 ? `${told}, and gave the same ${writes === 1 ? "answer" : "answers"}. Nothing is lost.`
    : `${told}, but answered ${differed === writes ? "differently" : `${differed.toLocaleString("en-US")} of them differently`}. Some clients may know something that is not true.`;
}

const endOf = (r: Recovery) => Math.max(...r.steps.map((s) => s.at));

export const stepWords = (r: Pick<Recovery, "machine" | "from" | "to">, hand = false): Record<Step, string> => ({
  suspected: `${r.from ?? "The server"} does not answer any more`,
  fencing: hand ? "Stop the old copy and make sure" : "Cut its power and check it is off",
  choosing: "Pick the newest snapshot",
  retiring: "Copy its disk, remove the old record",
  restoring: `Start ${r.machine} on ${r.to ?? "a healthy server"}`,
  rerouting: "Send its traffic there",
  done: `${r.machine} is back`,
});

export function workerWords(w: Worker, live: Live): Said {
  if (lostPower(w, live)) return { mark: "bad", text: "Power off" };
  if (switchedOn(w, live)) return { mark: "wait", text: "Power is on again" };
  const silent = silentFor(w, live);
  if (silent !== null) return { mark: "wait", text: `No answer for ${age(silent)}` };
  if (w.health === "alive") return { mark: "good", text: "Running" };
  return { mark: "bad", text: w.power === "off" ? "Dead, power off" : w.power === "on" ? "Dead, power still on" : "Dead, power not confirmed" };
}
export function machineWords(m: Machine, worker: Worker | undefined, starting: boolean, recoveries: Recovery[]): Said {
  if (starting) return { mark: "wait", text: "Starting" };
  const down = worker?.health === "dead" || isOff(m);
  if (lostMemory(m.name, recoveries)) return { mark: "bad", text: down ? "Down" : "Restarted, memory lost" };
  if (m.state === "failed") return { mark: "bad", text: "Not restored" };
  if (m.state === "recovering") return { mark: "wait", text: "Recovering" };
  if (blocked(m)) return { mark: "wait", text: "Not protected, with a warning" };
  if (m.state === "unprotected" && isOff(m)) return { mark: "none", text: "Not running" };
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
/** `ages` is false in a replay of a recovery that doesn't say when its snapshots were taken. */
export function snapshotWords(m: Machine, now: number, worker: Worker | undefined, recoveries: Recovery[], ages = true): Said | null {
  const old = snapshotAge(m, now);
  if (old === null) return null;
  if (!ages) return { mark: "none", text: "Snapshot" };
  const late = worker?.health !== "dead" && isLate(m, now, recoveries);
  return { mark: late ? "wait" : "none", text: `Snapshot ${age(old)} old${late ? ", late" : ""}` };
}

export type Story = {
  tone: "calm" | "alarm" | "back";
  head: string;
  /** Text between backticks is a command, and each line is a paragraph. */
  detail: string;
  /** What to do about it, when that isn't part of the detail. */
  next?: string;
  command?: string;
  /** Lifeline's own words about what went wrong. */
  reason?: string;
  /** The recovery whose steps belong under the headline. */
  show: Recovery | null;
  /** Otherwise the latest one, for a link. */
  last: Recovery | null;
  offer: "recording" | "replay" | null;
};

const stoppedAt = (r: Recovery): Step | null => timings(r, 0).steps.find((s) => s.state === "stopped")?.step ?? null;

/** Virtax's own message can be empty, and then Lifeline's sentence ends in a colon. */
export const reasonWords = (reason: string) => reason.replace(/[\s:.]+$/, "") + ".";

/**
 * The API's warnings are sentences, but some come without a capital and a full stop. A machine keeps its own spelling.
 * Several machines can have the same problem, and one machine can have two. Each problem is said once, on a line of its own.
 */
function warnings(of: Machine[]): string {
  const problems = of.flatMap((m) => reasonWords(m.warning!).split(/(?<=\.) (?!Next: )/)
    .map((text) => text.startsWith(`${m.name} `) ? text : text.charAt(0).toUpperCase() + text.slice(1)));
  return [...new Set(problems)].join("\n");
}

/** What went wrong, and the same way out that `resurgo status` gives. */
function whyNot(r: Recovery | undefined, machine: string): Pick<Story, "detail" | "next" | "command" | "reason"> {
  const command = `resurgo restore ${machine}`, reason = r?.reason ? reasonWords(r.reason) : undefined;
  switch (r && stoppedAt(r)) {
    case "fencing": return {
      detail: `${r!.from} could not be confirmed off, so the old copy may still be running. Two copies could damage its data.`,
      next: `Fix the power control of ${r!.from}, then run this where Resurgo runs:`, command, reason,
    };
    case "choosing": return r!.point === null
      ? { detail: "It had no snapshot that Resurgo may use.", next: `Start ${r!.from ?? "its server"} again. ${machine} then starts without its memory, and is protected again.`, reason }
      : { detail: "No healthy server could take it.", next: "Free some room or bring a server back, then run this where Resurgo runs:", command, reason };
    case "retiring": return { detail: "Its old record could not be removed, so it might have started twice.", next: "Check virtax, then run this where Resurgo runs:", command, reason };
    case "restoring": return { detail: "It didn’t start from the snapshots that Resurgo tried.", next: "Fix the cause, then run this where Resurgo runs:", command, reason };
    case "rerouting": return { detail: `It started${r!.to ? ` on ${r!.to}` : ""}, but it didn’t answer there.`, next: `Check ${machine} itself, or start it again with this where Resurgo runs:`, command, reason };
    default: return { detail: "Resurgo stopped before it was back.", next: "To try again, run this where Resurgo runs:", command, reason };
  }
}

/** `ages` is false in a replay of a recovery that doesn't say when its snapshots were taken. Then nothing can be late. */
export function tell(live: Live, now: number, thisComputer = Date.now(), ages = true): Story {
  // A refused request changed nothing, so `resurgo status` leaves it out as well. For a machine that restarted, nothing was tried.
  const past = live.recoveries.filter((r) => r.steps.length > 0 && ending(r) !== "refused" && ending(r) !== "restarted");
  const last = showing(past.filter((r) => r.result !== "running"))[0] ?? null;
  const base = { show: null, last, offer: null } as const;
  const since = age((thisComputer - (live.heardAt ?? thisComputer)) / 1000);

  if (live.link === "lost" && live.unreadable) {
    return { ...base, tone: "alarm", head: "Can’t read Resurgo’s answers.", detail: `${live.problem} The status API and this page don’t agree, so one of them needs a fix.`, offer: live.status ? null : "recording" };
  }
  if (live.link === "lost" && live.told) {
    const says = `Its status API answers, but only to say: “${reasonWords(live.told)}”`, check = "To check, run this where Resurgo runs:";
    return live.status
      ? { ...base, tone: "alarm", head: "No fresh news from Resurgo.", detail: `${says} The last news came ${since} ago.`, next: `Resurgo may still be protecting your machines. ${check}`, command: "resurgo status" }
      : { ...base, tone: "alarm", head: "No news from Resurgo.", detail: says, next: check, command: "resurgo status", offer: "recording" };
  }
  if (!live.status) {
    if (live.link !== "lost") return { ...base, tone: "calm", head: "Connecting to Resurgo.", detail: "" };
    return {
      ...base, tone: "alarm", offer: "recording", head: "Can’t reach Resurgo.",
      detail: "Its status API only answers on the computer that runs it. Open a tunnel with this command, with that computer’s name for SERVER, and the page connects by itself:",
      command: "ssh -L 7600:127.0.0.1:7600 SERVER",
    };
  }
  if (live.link === "lost") {
    return {
      ...base, tone: "alarm", head: "Lost contact with Resurgo.",
      detail: `The last news came ${since} ago. Resurgo may still be protecting your machines. To check, run this where Resurgo runs:`,
      command: "resurgo status",
    };
  }

  const { machines, workers } = live.status;
  const worker = (name: string | null) => workers.find((w) => w.name === name);
  const dead = workers.filter((w) => w.health === "dead");
  const covered = machines.filter((m) => m.state !== "unprotected");
  const moving = showing(past).filter((r) => r.result === "running");
  const running = moving.filter((r) => !byHand(r));

  if (running.length) {
    const names = [...new Set(running.map((r) => r.machine))];
    const from = [...new Set(running.flatMap((r) => r.from ?? []))];
    const who = list(from), are = from.length > 1 ? "are" : "is";
    const reached = (step: Step) => running.some((r) => r.steps.some((s) => s.step === step));
    const show = running[0]!;
    if (reached("choosing")) {
      const to = [...new Set(running.flatMap((r) => r.to ?? []))], copies = names.length > 1 ? "their copies" : "the copy";
      const too = [...new Set(running.flatMap((r) => (targetDied(r, live) ? r.to! : [])))];
      if (too.length) {
        const left = workers.some((w) => asItIs(w, live).health === "alive"), coming = workers.filter((w) => switchedOn(w, live)).map((w) => w.name);
        return {
          ...base, tone: "alarm", show: targetDied(show, live) ? { ...show, to: null } : show,
          head: left ? `Bringing ${list(names)} back.` : `No server is left for ${list(names)}.`,
          detail: `${list(too)} died too. ` + (left ? `Resurgo makes sure that ${too.length > 1 ? "they are" : "it is"} off, and then starts ${copies} on another server.`
            : coming.length ? `${list(coming)} ${coming.length > 1 ? "have" : "has"} power again. Resurgo goes on by itself as soon as virtax calls ${coming.length > 1 ? "them" : "it"} alive.`
            : "Turn a server on, and Resurgo goes on by itself."),
        };
      }
      // With no other server left, it goes back to the one it came from, once that one is on again.
      const again = to.length === 1 && from.length === 1 && to[0] === from[0];
      return {
        ...base, tone: "alarm", show, head: `Bringing ${list(names)} back.`,
        detail: again ? `${who} was off for certain, and it is on again. So ${copies} in the pool can start there.`
          : `${who} ${are} off for certain, so ${copies} in the pool can start on ${to.length ? list(to) : "a healthy server"}.`,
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
      detail: `${from.length > 1 ? "They don’t" : "It doesn’t"} answer any more. Resurgo makes sure of that first, so that a short hiccup doesn’t move anything.`,
    };
  }

  if (moving.length) {
    const show = moving[0]!, sure = show.steps.some((s) => s.step === "choosing");
    return {
      ...base, tone: "alarm", show, head: `Restoring ${list([...new Set(moving.map((r) => r.machine))])} by hand.`,
      detail: sure ? `The old copy is off for certain, so the snapshot can start on ${show.to ?? "a healthy server"}.`
        : "Someone asked for this with `resurgo restore`. The old copy has to stop first, because two copies running at once could damage its data. Making sure can take 17 seconds.",
    };
  }

  const lost = machines.filter((m) => lostMemory(m.name, live.recoveries));
  const failed = machines.filter((m) => m.state === "failed" && !lost.includes(m));
  if (failed.length) {
    const names = failed.map((m) => m.name);
    const why = past.filter((r) => r.result === "failed" && r.machine === names[0]).sort((a, b) => endOf(b) - endOf(a))[0];
    return {
      ...base, tone: "alarm", show: why ?? null, head: `${list(names)} ${names.length > 1 ? "were" : "was"} not restored.`,
      ...whyNot(why, names[0]!),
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

  if (lost.length) {
    const names = lost.map((m) => m.name), many = names.length > 1, there = lost.every((m) => m.worker !== null);
    return {
      ...base, tone: "alarm", head: `${list(names)} restarted and lost ${many ? "their" : "its"} memory.`,
      detail: (there ? `${many ? "They run" : "It runs"} on ${list([...new Set(lost.flatMap((m) => m.worker ?? []))])}, but from the beginning. `
        : many ? "Not all of them are running now. " : "It isn’t running now. ")
        + `${many ? "Their last good snapshots are" : "Its last good snapshot is"} kept, and no new ones are taken until you choose.`,
      next: (there ? "To go on like this, take the label `resurgo/protect` off, and put it back 5 seconds later. " : "") + `To go back to ${many ? "a" : "that"} snapshot, `
        + `without what ${many ? "the machine" : names[0]} did since, run this ${many ? "for each of them " : ""}where Resurgo runs:`,
      command: `resurgo restore ${names[0]}`,
    };
  }

  // Resurgo is faster than virtax. Once everything from a server is back on another one, its power cut is old news, even while virtax still calls it alive.
  const handled = (w: Worker) => !covered.some((m) => m.worker === w.name) && past.some((r) => r.result === "done" && !byHand(r) && r.from === w.name && now - endOf(r) < JUST_BACK);
  const cut = workers.filter((w) => lostPower(w, live) && !handled(w));
  if (cut.length) {
    const many = cut.length > 1, there = covered.filter((m) => cut.some((w) => w.name === m.worker));
    const kept = there.filter((m) => m.last_ready_at !== null).map((m) => m.name);
    return {
      ...base, tone: "alarm", head: `${list(cut.map((w) => w.name))} ${many ? "have lost their" : "has lost its"} power.`,
      detail: `virtax hasn’t noticed, so it still calls the ${many ? "servers" : "server"} running. `
        + (kept.length ? `The newest ${kept.length > 1 ? "snapshots" : "snapshot"} of ${list(kept)} ${kept.length > 1 ? "are" : "is"} already in the pool.`
          : there.length ? `${list(there.map((m) => m.name))} ${there.length > 1 ? "have" : "has"} no snapshot yet.` : "No protected machine runs there."),
    };
  }

  const silent = workers.filter((w) => silentFor(w, live) !== null);
  if (silent.length > 1 && silent.length === workers.length) {
    return { ...base, tone: "calm", head: "No server answers Resurgo.", detail: "virtax still calls them alive, so the fault is probably between Resurgo and the servers." };
  }
  if (silent.length) {
    const many = silent.length > 1, there = covered.filter((m) => silent.some((w) => w.name === m.worker)).map((m) => m.name);
    return {
      ...base, tone: "calm", head: `${list(silent.map((w) => w.name))} ${many ? "have" : "has"} stopped answering.`,
      detail: `virtax still calls ${many ? "them" : "it"} alive. `
        + (there.length ? `If ${many ? "they are" : "it is"} found dead too, Resurgo moves ${list(there)}.` : "No protected machine runs there."),
    };
  }

  const off = machines.filter(isOff);
  if (last?.result === "done" && !off.some((m) => m.name === last.machine) && now - endOf(last) < (dead.length ? JUST_BACK : RECENT)) {
    const hand = byHand(last);
    const near = hand ? [last] : past.filter((r) => r.result === "done" && !byHand(r) && r.from === last.from && Math.abs(endOf(r) - endOf(last)) < JUST_BACK);
    const names = [...new Set(near.map((r) => r.machine))].sort();
    const total = Math.max(...near.map((r) => timings(r, now).total));
    const strict = machines.find((m) => m.name === last.machine)?.strict;
    const many = names.length > 1, on = list([...new Set(near.flatMap((r) => r.to ?? []))]);
    return {
      ...base, tone: "back", show: last, offer: "replay",
      head: many ? `${list(names)} are back, with their memory.` : `${names[0]} is back, with its memory.`,
      detail: (hand ? `It was restored by hand on ${last.to}, in ${seconds(total)}. `
        : `${many ? "They were" : "It was"} back on ${on}${on === last.from ? "," : ""} ${seconds(total)} after ${on === last.from ? "that server" : last.from} was found dead. `)
        + (strict && !many ? again(last.heard) : `Anything ${many ? "they" : "it"} did after ${many ? "their" : "its"} last snapshot is gone.`),
    };
  }

  const warned = machines.filter((m) => m.warning);
  if (warned.length) return { ...base, tone: "calm", head: `${list(warned.map((m) => m.name))} ${warned.length > 1 ? "need" : "needs"} a look.`, detail: warnings(warned) };

  const late = covered.filter((m) => ages && isLate(m, now, past));
  if (late.length) {
    const on = [...new Set(late.flatMap((m) => m.worker ?? []))];
    return {
      ...base, tone: "calm", head: late.length > 1 ? `Snapshots of ${list(late.map((m) => m.name))} are late.` : `${late[0]!.name}’s next snapshot is late.`,
      detail: `They come every 5 seconds. virtax still calls ${list(on)} alive.`,
    };
  }
  if (!covered.length && !off.length) {
    return {
      ...base, tone: "calm", head: "Nothing is protected yet.",
      detail: machines.length
        ? `${list(machines.map((m) => m.name))} ${machines.length > 1 ? "have" : "has"} no copy in the pool, so ${machines.length > 1 ? "they" : "it"} can’t be brought back. Add this label to a machine, and its first snapshot appears within 10 seconds:`
        : "Start a machine with this label, and its first snapshot appears within 10 seconds:",
      command: "resurgo/protect=true",
    };
  }
  const alive = workers.filter((w) => w.health === "alive");
  if (dead.length && alive.length === 1) {
    return { ...base, tone: "calm", head: "Running on one server.", detail: `${list(dead.map((w) => w.name))} ${dead.length > 1 ? "are" : "is"} still down. Until another server is up, nothing can take over if ${alive[0]!.name} dies.` };
  }
  if (last && ending(last) === "called off" && now - endOf(last) < RECENT) {
    const stayed = [...new Set(past.filter((r) => ending(r) === "called off" && r.from === last.from && Math.abs(endOf(r) - endOf(last)) < JUST_BACK).map((r) => r.machine))].sort();
    return {
      ...base, tone: "calm", head: `${last.from} is alive again.`,
      // Nobody can tell the two apart yet. If it restarted, Lifeline sees that at the next snapshot.
      detail: `${list(stayed)} stayed there, so nothing was moved. If only the network failed, nothing is lost. If ${last.from} restarted, ${list(stayed)} started again without ${stayed.length > 1 ? "their" : "its"} memory.`,
    };
  }
  if (off.length) {
    const many = off.length > 1;
    return {
      ...base, tone: "calm", head: `${list(off.map((m) => m.name))} ${many ? "are" : "is"} not running.`,
      detail: `Someone stopped ${many ? "them, or their programs" : "it, or its program"} ended. Resurgo doesn’t start ${many ? "them" : "it"} again, and takes no snapshots of ${many ? "them" : "it"} until ${many ? "they run" : "it runs"}.`,
    };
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

/** The headline over all recoveries. One failure is never hidden by the ones that worked, or by one still running. */
export function tally(tried: number, back: number, failed: number): string {
  if (failed > 0 && failed < tried) return `${failed} of ${tried} recoveries failed.`;
  if (failed === 0 && back < tried) return "A recovery is running now.";
  const how = failed ? "failed" : "worked";
  return tried === 1 ? `One recovery, and it ${how}.` : tried === 2 ? `Both recoveries ${how}.` : `All ${tried} recoveries ${how}.`;
}
