/** Made-up runs, for working on the evidence page before there are real ones. Never part of the built page. */
import type { Evidence, Outcome, Run } from "../src/live/evidence.ts";

export function madeUp(): Evidence {
  const from = Date.parse("2026-12-30T19:00:00Z");
  const runs = Array.from({ length: 43 }, (_, n): Run => {
    const early = n < 3, strict = n >= 33, i = n - 3;
    const fault = early || strict ? "power" : (["power", "network", "pause"] as const)[Math.floor(i / 10)]!;
    const wobble = ((n * 7919) % 97) / 97, seen = 6800 + wobble * 6000, back = seen + 2380 + wobble * 1900;
    const lost = n === 17, slow = n === 28; // one that lost a write, one that never came back
    const promises: Outcome[] = ["pass", lost ? "fail" : "pass", "pass", slow ? "fail" : "pass", strict ? "pass" : "not_run"];
    const steps = ([["suspected", 0], ["fencing", 2000], ["choosing", 2065], ["retiring", 2070], ["restoring", 2110], ["rerouting", back - seen - 105], ["done", back - seen]] as const)
      .slice(0, slow ? 2 : 7).map(([step, after]) => ({ step, after_ms: Math.round(seen + after) }));
    return {
      run: `r-${String(n + 1).padStart(4, "0")}`, counted: !early, fault, strict, seed: n + 1, commit: "e159eb4aa", fault_at: from + (early ? -9 + n : i * 0.2) * 3_600_000,
      first_good_answer_ms: slow ? null : Math.round(back), first_confirmed_write_ms: slow ? null : Math.round(back + (strict ? 3400 + wobble * 900 : 140)), data_lost_ms: slow ? null : strict ? 0 : Math.round(900 + wobble * 4200), writes_confirmed: 3800 + ((n * 131) % 700),
      promises, result: lost || slow ? "fail" : "pass", recovery: `rec_${n}`, timeline: { machine: "kv", from: "worker-0", to: slow ? null : "worker-1", steps },
    };
  });
  return { counted_from: from, runs };
}
