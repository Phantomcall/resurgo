//! Promise 5: in strict mode, no confirmed write is ever lost when a worker dies.

use super::answers;
use super::verdict::{Verdict, count};
use super::writes::{NO_LOG, Write};
use crate::evidence::Evidence;
use crate::history::Answer;

pub(super) fn check(evidence: &Evidence, writes: Option<&[Write]>) -> Verdict {
    if !evidence.strict {
        return Verdict::not_run("Strict mode was off.");
    }
    let Some(writes) = writes else { return Verdict::not_run(NO_LOG) };
    let lost: Vec<_> = writes.iter().filter(|write| write.lost()).collect();
    if let Some(first) = lost.first() {
        return Verdict::fail(format!(
            "Lost {} of the {} confirmed writes. The first: {first}.",
            lost.len(),
            writes.len()
        ));
    }
    if !writes.iter().any(|write| write.confirmed_ns < evidence.fault_ns) {
        return Verdict::not_run("No write was confirmed before the fault, so none could be lost.");
    }
    if evidence.called_off {
        return Verdict::pass(format!("Nothing was restored, and all {} confirmed writes are there.", writes.len()));
    }
    let Some(snapshot) = evidence.snapshot_ns else {
        return Verdict::not_run(
            "It is not known when the restored snapshot began, so nothing shows that a write was at risk.",
        );
    };
    // A proxy that answers too early is only found out by a write that the snapshot may not hold. A good proxy never
    // confirms such a write while the old copy runs, so an unknown one counts too. A failed one never reached it.
    let reached = evidence.calls.iter().filter(|call| call.answer != Answer::Failed);
    let risky = snapshot..answers::old_until_ns(evidence);
    let at_risk = reached.filter(|call| risky.contains(&call.start_ns)).count() as u64;
    if at_risk == 0 {
        return Verdict::not_run(
            "No write reached the old copy after the restored snapshot began, so none was at risk.",
        );
    }
    Verdict::pass(format!(
        "All {} confirmed writes are there. {} that reached the old copy after the snapshot began put it to the test.",
        writes.len(),
        count(at_risk, "call")
    ))
}
