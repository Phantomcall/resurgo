//! Tells the answers to the probe apart: those of the old copy, and those of the new one.

use crate::evidence::{Evidence, Probe};

/// The `started_at` that the service gave last before the fault.
pub(super) fn before(evidence: &Evidence) -> Option<&str> {
    let before = evidence.probes.iter().filter(|probe| probe.end_ns < evidence.fault_ns);
    before.filter_map(|probe| probe.started_at.as_deref()).next_back()
}

/// The good answers of the new copy, each with its `started_at`.
///
/// Only requests sent after the power-off was confirmed count. After a pause, the old copy can still answer until then.
pub(super) fn after(evidence: &Evidence) -> impl Iterator<Item = (&Probe, &str)> {
    let sent_after = |probe: &&Probe| evidence.power_off_ns.is_some_and(|off| probe.start_ns > off);
    evidence.probes.iter().filter(sent_after).filter_map(|probe| Some((probe, probe.started_at.as_deref()?)))
}

/// How long after the fault the first good answer of the new copy came, in nanoseconds.
pub(super) fn first_good_ns(evidence: &Evidence) -> Option<u64> {
    after(evidence).map(|(probe, _)| probe.end_ns).min().map(|end| end.saturating_sub(evidence.fault_ns))
}
