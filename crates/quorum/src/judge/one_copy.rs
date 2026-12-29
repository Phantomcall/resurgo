//! Promise 3: the old and new copies never both accept writes.
//!
//! The new copy has the old one's address, so a write that was accepted there after the power-off says nothing alone.
//! What counts is whether the new copy has it. If not, another copy took it.

use super::verdict::{Verdict, count};
use super::writes::{self, NO_LOG, Write};
use crate::evidence::Evidence;

pub(super) fn check(evidence: &Evidence, writes: Option<&[Write]>) -> Verdict {
    // Nothing else is needed to see that there are two.
    if let Some(returned) = evidence.returned
        && returned.machines > 0
    {
        let machines = count(returned.machines, "machine");
        // Only a power cut turns the old worker off by itself. After another fault, its machine is still the only one,
        // unless a snapshot was restored too.
        if evidence.power_off_ns.is_some() {
            return Verdict::fail(format!(
                "The old worker came back running {machines}, so there is more than one copy."
            ));
        }
        if evidence.snapshot_ns.is_some() {
            return Verdict::fail(format!(
                "The old worker still runs {machines}, but a new copy was started. Its power was never off."
            ));
        }
    }
    // Without this, nobody would see it in strict mode: no write is confirmed in that time, so none is lost.
    if let (Some(on), Some(restoring)) = (evidence.still_on_ns, evidence.restoring_ns)
        && on > restoring
    {
        return Verdict::fail(format!(
            "Lifeline started a new copy while the old worker was on, and for at least {} ms both could run.",
            (on - restoring) / 1_000_000
        ));
    }
    let (Some(writes), Some(direct)) = (writes, writes::confirmed(evidence, &evidence.direct)) else {
        return Verdict::not_run(NO_LOG);
    };
    let Some(off) = evidence.power_off_ns else {
        return Verdict::not_run("The power-off was never confirmed, so nothing shows when the old copy ended.");
    };
    let after: Vec<_> = writes.iter().filter(|write| write.sent_ns > off).collect();
    let direct_after = direct.iter().filter(|write| write.sent_ns > off);
    if let Some(taken) = after.iter().copied().chain(direct_after).find(|write| write.missing()) {
        return Verdict::fail(format!(
            "Another copy took a write after the power-off: {taken} in the new copy, although it was confirmed."
        ));
    }
    if after.is_empty() {
        return Verdict::not_run(
            "No write was confirmed after the power-off, so nothing shows that a new copy takes any.",
        );
    }
    let Some(returned) = evidence.returned else {
        return Verdict::not_run("The old worker was never on again, so nothing shows that the old copy stays away.");
    };
    if !direct.iter().any(|write| write.confirmed_ns < evidence.fault_ns) {
        return Verdict::not_run(
            "No direct write reached the old copy before the fault, so a later one proves nothing.",
        );
    }
    let tried = evidence.direct.iter().filter(|call| call.start_ns > returned.back_ns).count();
    if tried == 0 {
        return Verdict::not_run("Nobody tried to write straight to the old copy after its worker was back.");
    }
    Verdict::pass(format!(
        "The new copy has all {} confirmed after the power-off. The old worker came back without a machine, and no other \
         copy took {} sent to the old address.",
        count(after.len() as u64, "write"),
        count(tried as u64, "write")
    ))
}
