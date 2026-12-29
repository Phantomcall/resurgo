//! Reads in Lifeline's log whether it suspects that a worker is dead. If the worker is alive again before Lifeline acts,
//! it makes no record of a recovery, so nothing else shows that it had noticed anything.

/// What Lifeline writes when virtax first calls a worker dead. It acts 2 seconds later.
pub const RAISED: &str = "suspected: virtax reports the worker as dead";
/// What it writes when the worker is alive again before that.
pub const DROPPED: &str = "false alarm: the worker is alive";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suspicion {
    Raised,
    Dropped,
}

/// The last thing that it said about this worker. `None` if it never suspected it.
pub fn last(log: &str, worker: &str) -> Option<Suspicion> {
    let about = format!("worker=\"{worker}\"");
    log.lines().rev().filter(|line| line.contains(&about)).find_map(|line| {
        let raised = line.contains(RAISED).then_some(Suspicion::Raised);
        raised.or(line.contains(DROPPED).then_some(Suspicion::Dropped))
    })
}
