//! Promise 2: if a write confirmed by the old copy survived, all of that client's earlier ones did too.
//!
//! Only writes that the old copy confirmed count. After a recovery, clients carry on with higher numbers, so a gap
//! between the last write that survived and the first new one is the loss that promise 1 allows.

use std::collections::HashMap;

use super::verdict::Verdict;
use super::writes::{NO_LOG, Write};
use crate::evidence::Evidence;

pub(super) fn check(evidence: &Evidence, writes: Option<&[Write]>) -> Verdict {
    let Some(writes) = writes else { return Verdict::not_run(NO_LOG) };
    if evidence.one_copy_from_ns().is_none() {
        return Verdict::not_run("The power-off was never confirmed, so nothing shows which copy confirmed a write.");
    }
    // Each client's writes come in the order of their numbers, so one pass is enough.
    let mut first_lost: HashMap<&str, &Write> = HashMap::new();
    let (mut survived, mut had_earlier) = (0, false);
    for write in writes.iter().filter(|write| write.from_old) {
        if write.lost() {
            first_lost.entry(write.client).or_insert(write);
        } else if let Some(lost) = first_lost.get(write.client) {
            return Verdict::fail(format!("A hole: {lost}, but its later write {} is there.", write.seq));
        } else {
            survived += 1;
            had_earlier |= write.seq > 1;
        }
    }
    if !had_earlier {
        return Verdict::not_run(
            "No write of the old copy survived that had an earlier one, so there was no place for a hole.",
        );
    }
    Verdict::pass(format!("{survived} writes of the old copy survived, each with all the earlier ones of its client."))
}
