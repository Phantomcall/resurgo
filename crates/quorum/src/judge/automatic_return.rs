//! Promise 4: the service answers again without human help, within 30 seconds of the failure.

use super::answers;
use super::verdict::Verdict;
use crate::evidence::Evidence;

/// The promised time, counted from the fault.
const LIMIT_NS: u64 = 30_000_000_000;

pub(super) fn check(evidence: &Evidence) -> Verdict {
    let first = answers::first_good_ns(evidence);
    if evidence.helped {
        // Then the time says how fast that person was. But the service has to come back all the same.
        return match first {
            Some(after) => Verdict::not_run(format!(
                "Both workers were off, so a person had to turn one on. The first good answer came {} after the fault.",
                seconds(after)
            )),
            None => Verdict::fail("There was no good answer, not even after a person had turned a worker on."),
        };
    }
    match first {
        Some(after) if after <= LIMIT_NS => {
            return Verdict::pass(format!("The first good answer came {} after the fault.", seconds(after)));
        }
        Some(after) => {
            return Verdict::fail(format!(
                "The first good answer came {} after the fault. The limit is {}.",
                seconds(after),
                seconds(LIMIT_NS)
            ));
        }
        None => {}
    }
    let watched = evidence.probes.iter().map(|probe| probe.end_ns).max().unwrap_or(0).saturating_sub(evidence.fault_ns);
    if watched < LIMIT_NS {
        return Verdict::not_run(format!(
            "There was no good answer, but the probe stopped {} after the fault. The limit is {}.",
            seconds(watched),
            seconds(LIMIT_NS)
        ));
    }
    if evidence.power_off_ns.is_none() {
        return Verdict::fail("The power-off was never confirmed, so no answer is known to come from a new copy.");
    }
    Verdict::fail(format!("There was no good answer within {} after the fault.", seconds(watched)))
}

/// Such as "14.7 s". Rounded up, so that a time over the limit never looks like one within it.
fn seconds(ns: u64) -> String {
    let tenths = ns.div_ceil(100_000_000);
    format!("{}.{} s", tenths / 10, tenths % 10)
}
