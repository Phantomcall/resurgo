//! Reads in Lifeline's log whether it suspects that a worker is dead. If the worker is alive again before Lifeline acts,
//! it makes no record of a recovery, so nothing else shows that it had noticed anything.

use jiff::{SignedDuration, Timestamp};

/// What Lifeline writes when virtax first calls a worker dead. It acts 2 seconds later.
pub const RAISED: &str = "suspected: virtax reports the worker as dead";
/// What it writes when a worker has not answered it for half a second. It acts when that has lasted for 3 seconds.
pub const STOPPED: &str = "suspected: the server has stopped answering";
/// What it writes when the worker answers again before that.
pub const ANSWERS: &str = "false alarm: the server answers again";
/// What it writes when it has noticed by itself that the worker is dead, which is mostly long before virtax does. It acts
/// at once.
pub const NOTICED: &str = "suspected: the worker does not answer Lifeline";
/// What it writes when the worker is alive again before that.
pub const DROPPED: &str = "false alarm: the worker is alive";
/// What it writes when it sees that later. That can still be the very look at which it would have acted.
pub const ALIVE_AGAIN: &str = "the worker is alive again";

/// Lifeline acts after 3 seconds without an answer, or at its first look 2 seconds after virtax's report. If it couldn't
/// look for 4 seconds, it starts all over. So if a worker was suspected for longer than both together, Lifeline should have
/// done something about it.
const LIMIT: SignedDuration = SignedDuration::from_secs(6);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suspicion {
    Raised,
    /// The worker was alive again before Lifeline had to act.
    Dropped,
    /// The worker is alive again, but Lifeline had to act before, and this doesn't say that it did.
    Outlived,
}

/// How its last suspicion of this worker stands. `None` if there never was one.
pub fn last(log: &str, worker: &str) -> Option<Suspicion> {
    let about = format!("worker=\"{worker}\"");
    let (mut last, mut since) = (None, None);
    for line in log.lines().filter(|line| line.contains(&about)) {
        if [RAISED, STOPPED, NOTICED].iter().any(|words| line.contains(words)) {
            (last, since) = (Some(Suspicion::Raised), time(line));
        } else if line.contains(DROPPED) {
            last = Some(Suspicion::Dropped);
        } else if line.contains(ALIVE_AGAIN) || line.contains(ANSWERS) {
            let took = time(line).zip(since).map(|(now, since)| now.duration_since(since));
            let in_time = took.is_some_and(|took| took <= LIMIT);
            last = Some(if in_time { Suspicion::Dropped } else { Suspicion::Outlived });
        }
    }
    last
}

/// Each line begins with it.
fn time(line: &str) -> Option<Timestamp> {
    line.split_whitespace().next()?.parse().ok()
}
