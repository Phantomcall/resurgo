//! Promise 5: in strict mode, no confirmed write is ever lost when a worker dies.

use super::verdict::Verdict;
use super::writes::{NO_LOG, Write};
use crate::evidence::Evidence;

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
    let Some(snapshot) = evidence.snapshot_ns else {
        return Verdict::not_run(
            "It is not known when the restored snapshot began, so nothing shows that a write was at risk.",
        );
    };
    // A proxy that answers too early is only found out by a write that the snapshot may not hold. A good proxy never
    // confirms such a write before the fault, so every call counts here, whatever the client was told.
    let at_risk = evidence.calls.iter().filter(|call| (snapshot..evidence.fault_ns).contains(&call.start_ns)).count();
    if at_risk == 0 {
        return Verdict::not_run("No write was sent between the restored snapshot and the fault, so none was at risk.");
    }
    Verdict::pass(format!(
        "All {} confirmed writes are there. {at_risk} calls between the snapshot and the fault put it to the test.",
        writes.len()
    ))
}
