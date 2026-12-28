/** Made-up runs, for working on the evidence page before there are real ones. Never part of the built page. */
import type { Evidence, Outcome, Run } from "../src/live/evidence.ts";

export function madeUp(): Evidence {
  const from = Date.parse("2026-12-30T19:00:00Z");
  const runs = Array.from({ length: 43 }, (_, n): Run => {
    const early = n < 3, strict = n >= 33, i = n - 3;
    const fault = early || strict ? "power" : (["power", "network", "pause"] as const)[Math.floor(i / 10)]!;
    const wobble = ((n * 7919) % 97) / 97, seen = 6800 + wobble * 6000, back = seen + 2380 + wobble * 1900;
    // One that has a hole, one that never came back, and one that kept its promises but has a damaged log.
    const lost = n === 17, slow = n === 28, twice = n === 38;
    const promises: Outcome[] = ["pass", lost ? "fail" : "pass", "pass", slow ? "fail" : "pass", strict ? "pass" : "not_run"];
    const steps = ([["suspected", 0], ["fencing", 2000], ["choosing", 2065], ["retiring", 2070], ["restoring", 2110], ["rerouting", back - seen - 105], ["done", back - seen]] as const)
      .slice(0, slow ? 2 : 7).map(([step, after]) => ({ step, after_ms: Math.round(seen + after) }));
    const confirmed = 3800 + ((n * 131) % 700), before = Math.round(confirmed * 0.4), after = Math.round(confirmed * 0.5);
    const reasons = [
      `All ${before} writes confirmed before the snapshot are there, and the memory was kept.`,
      lost ? "A hole: write 141 of r-0018-c3 is missing, but its later write 143 is there."
        : `${before - 8} writes of the old copy survived with every earlier write of their client.`,
      slow ? "No write was confirmed after the power-off, so nothing shows that a new copy takes any."
        : `The new copy has all ${after} writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 4 writes sent to the old address.`,
      slow ? "There was no good answer within 60.0 s after the fault." : `The first good answer came ${(Math.ceil(back / 100) / 10).toFixed(1)} s after the fault.`,
      strict ? `All ${confirmed} confirmed writes are there. 8 calls between the snapshot and the fault put it to the test.` : "Strict mode was off.",
    ];
    if (slow) promises[2] = "not_run";
    return {
      run: `r-${String(n + 1).padStart(4, "0")}`, counted: !early, fault, strict, seed: n + 1, commit: "e159eb4aa", fault_at: from + (early ? -9 + n : i * 0.2) * 3_600_000,
      first_good_answer_ms: slow ? null : Math.round(back), first_confirmed_write_ms: slow ? null : Math.round(back + (strict ? 3400 + wobble * 900 : 140)), data_lost_ms: slow ? null : strict ? 0 : Math.round(900 + wobble * 4200), writes_confirmed: confirmed,
      promises, reasons, strange: twice ? ["Stored twice: write 3 of r-0039-c1 at index 17."] : [], result: lost || slow || twice ? "fail" : "pass", recovery: `rec_${n}`, timeline: { machine: "kv", from: "worker-0", to: slow ? null : "worker-1", steps },
    };
  });
  return { counted_from: from, runs, broken_off: [{ run: "r-0044", why: "it was stopped by hand" }] };
}
