//! Promise 1: every write confirmed before the restored snapshot began is still there, and so is the memory. If nothing
//! was restored, that is every confirmed write.

use super::answers;
use super::verdict::Verdict;
use super::writes::{NO_LOG, Write};
use crate::evidence::Evidence;

pub(super) fn check(evidence: &Evidence, writes: Option<&[Write]>) -> Verdict {
    let started = answers::before(evidence);
    // This breaks the promise whatever happened to the writes, so it comes first.
    if let Some(before) = started
        && let Some((_, after)) = answers::after(evidence).find(|(_, after)| *after != before)
    {
        return Verdict::fail(format!(
            "The service restarted and lost its memory: started_at was {before}, and then {after}."
        ));
    }
    let Some(writes) = writes else { return Verdict::not_run(NO_LOG) };
    let (snapshot, which) = match evidence.snapshot_ns {
        _ if evidence.called_off => (u64::MAX, "confirmed writes"),
        Some(began) => (began, "writes confirmed before the snapshot"),
        None => return Verdict::not_run("It is not known when the restored snapshot began."),
    };
    let note = if evidence.called_off { "Nothing was restored. " } else { "" };
    let before: Vec<_> = writes.iter().filter(|write| write.confirmed_ns < snapshot).collect();
    let lost: Vec<_> = before.iter().filter(|write| write.lost()).collect();
    if let Some(first) = lost.first() {
        return Verdict::fail(format!(
            "{note}Lost {} of the {} {which}. The first: {first}.",
            lost.len(),
            before.len()
        ));
    }
    if before.is_empty() {
        return Verdict::not_run("No write was confirmed before the snapshot, so none of them could be missing.");
    }
    if started.is_none() || answers::after(evidence).next().is_none() {
        return Verdict::not_run("The probe has no good answer from both before and after, so the memory may be lost.");
    }
    Verdict::pass(format!("{note}All {} {which} are there, and the memory was kept.", before.len()))
}
