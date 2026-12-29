//! Measures the times that the report publishes. When in doubt, a time comes out longer and never shorter.

use super::answers;
use super::writes::Write;
use crate::evidence::Evidence;
use crate::history::{Answer, Call};

/// The numbers of `summary.json`, as section 8 of the PRD names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbers {
    /// From the fault to the first good answer, measured as promise 4 says. `None` if there was none.
    pub first_good_answer_ms: Option<u64>,
    /// From the fault to the first write that the copy that goes on confirmed. `None` if there was none.
    pub first_confirmed_write_ms: Option<u64>,
    /// How much confirmed work was lost. `None` if it can't be measured.
    pub data_lost_ms: Option<u64>,
    pub writes_confirmed: u64,
}

impl Numbers {
    /// For a run whose times can't be trusted.
    pub(super) fn none(evidence: &Evidence) -> Self {
        let writes_confirmed = confirmed(evidence).count() as u64;
        Self { first_good_answer_ms: None, first_confirmed_write_ms: None, data_lost_ms: None, writes_confirmed }
    }
}

fn confirmed(evidence: &Evidence) -> impl Iterator<Item = &Call> {
    evidence.calls.iter().filter(|call| matches!(call.answer, Answer::Confirmed { .. }))
}

pub(super) fn measure(evidence: &Evidence, writes: Option<&[Write]>) -> Numbers {
    // A write that was sent earlier and confirmed later may still be the old copy's.
    let from = evidence.one_copy_from_ns();
    let after = confirmed(evidence).filter(|call| from.is_some_and(|from| call.start_ns > from));
    let first = after.map(|call| call.end_ns).min().map(|end| end.saturating_sub(evidence.fault_ns));
    Numbers {
        first_good_answer_ms: answers::first_good_ns(evidence).map(ms),
        first_confirmed_write_ms: first.map(ms),
        data_lost_ms: writes.and_then(|writes| data_lost_ns(evidence, writes)).map(ms),
        writes_confirmed: confirmed(evidence).count() as u64,
    }
}

/// From the last confirmed write that survived to the fault. After a pause, the old copy goes on confirming writes, and
/// then it is to the last of those: they are lost too.
fn data_lost_ns(evidence: &Evidence, writes: &[Write]) -> Option<u64> {
    let last = |lost: bool| {
        let of_old = writes.iter().filter(|write| write.from_old && write.lost() == lost);
        of_old.map(|write| write.confirmed_ns).max()
    };
    match (last(false), last(true)) {
        (Some(_), None) => Some(0),
        (Some(kept), Some(lost)) => Some(lost.max(evidence.fault_ns).saturating_sub(kept)),
        (None, _) => None,
    }
}

fn ms(ns: u64) -> u64 {
    ns.div_ceil(1_000_000)
}
