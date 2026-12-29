//! `quorum replay`: plans a saved run again. The new run gets the same fault at the same moment, but real servers never
//! behave the same twice, so it can end in another way.

use super::plan::Plan;

/// The same plan for a new run. The moment of the fault is taken from the old plan and not worked out from the seed
/// again, so it stays the same even if we ever change how a seed is used.
pub fn plan(old: &Plan, run: String, commit: String) -> Plan {
    Plan { run, commit, replay_of: Some(old.run.clone()), ..old.clone() }
}

/// What the person at the terminal has to know before the run.
pub fn about(old: &Plan, new: &Plan) -> String {
    let seconds = std::time::Duration::from_millis(new.fault_after_ms).as_secs_f64();
    let second = if new.second.is_some() { ", and then the same second event" } else { "" };
    let same = format!(
        "this repeats {}: the same fault on {}, {seconds:.3} s after the load begins{second}",
        old.run, new.worker
    );
    if old.commit == new.commit {
        return same;
    }
    format!("{same}. But Resurgo is another version now: {}, and it was {}", new.commit, old.commit)
}
