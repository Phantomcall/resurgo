//! Tells the answers to the probe apart: those of the old copy, and those of the new one.

use crate::evidence::{Evidence, Probe};

/// The `started_at` that the service gave last before the fault.
pub(super) fn before(evidence: &Evidence) -> Option<&str> {
    let before = evidence.probes.iter().filter(|probe| probe.end_ns < evidence.fault_ns);
    before.filter_map(|probe| probe.started_at.as_deref()).next_back()
}

/// Until when the old copy certainly took requests. After a power cut or a network cut, that is until the fault. After a
/// pause it goes on until its power is off, and the probe asks it all the time, past the strict proxy.
pub(super) fn old_until_ns(evidence: &Evidence) -> u64 {
    let of_old = |probe: &&Probe| evidence.power_off_ns.is_some_and(|off| probe.end_ns < off);
    let good = evidence.probes.iter().filter(of_old).filter(|probe| probe.started_at.is_some());
    good.map(|probe| probe.start_ns).fold(evidence.fault_ns, u64::max)
}

/// The good answers of the copy that goes on, each with its `started_at`.
///
/// For the new copy, only requests sent after the power-off was confirmed count. After a pause, the old copy can still
/// answer until then.
pub(super) fn after(evidence: &Evidence) -> impl Iterator<Item = (&Probe, &str)> {
    let sent_after = |probe: &&Probe| evidence.one_copy_from_ns().is_some_and(|from| probe.start_ns > from);
    evidence.probes.iter().filter(sent_after).filter_map(|probe| Some((probe, probe.started_at.as_deref()?)))
}

/// How long after the fault the first good answer of that copy came, in nanoseconds.
pub(super) fn first_good_ns(evidence: &Evidence) -> Option<u64> {
    after(evidence).map(|(probe, _)| probe.end_ns).min().map(|end| end.saturating_sub(evidence.fault_ns))
}
