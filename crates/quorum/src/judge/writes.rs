//! Looks up every write that a client was told is saved in what the service still has.

use std::collections::{HashMap, HashSet};
use std::fmt;

use crate::evidence::Evidence;
use crate::history::{Answer, Call};

/// Why no promise about writes can be checked without the log.
pub(super) const NO_LOG: &str = "The service's log could not be read, so nothing shows which writes it still has.";

/// A write that a client was told is saved.
pub(super) struct Write<'a> {
    pub client: &'a str,
    pub seq: u64,
    pub sent_ns: u64,
    /// When the client was told.
    pub confirmed_ns: u64,
    /// Whether the old copy confirmed it for certain, because the client was told before the power-off was confirmed.
    /// An answer after that may come from either copy when the request was sent before.
    pub from_old: bool,
    fate: Fate,
}

#[derive(PartialEq, Eq)]
enum Fate {
    Kept,
    Missing,
    /// See [`came_late`].
    SavedAgain,
    /// A write that came back with another text is as lost as one that is gone.
    WrongText,
}

/// Every confirmed write of these calls, in their order. `None` if the service's log could not be read.
///
/// They are matched by client and number. An index is no use for it: the service gives a lost write's index to a later
/// one.
pub(super) fn confirmed<'a>(evidence: &Evidence, calls: &'a [Call]) -> Option<Vec<Write<'a>>> {
    let mut intact = HashMap::new();
    for write in evidence.stored.as_ref()? {
        // A write that is stored twice is there if one of the two is good. `strange` reports the other.
        *intact.entry((write.client.as_str(), write.seq)).or_insert(false) |= write.intact;
    }
    let late = came_late(evidence);
    let confirmed = calls.iter().filter(|call| matches!(call.answer, Answer::Confirmed { .. }));
    let writes = confirmed.map(|call| Write {
        client: &call.client,
        seq: call.seq,
        sent_ns: call.start_ns,
        confirmed_ns: call.end_ns,
        from_old: is_from_old(evidence, call),
        fate: match intact.get(&(call.client.as_str(), call.seq)) {
            _ if late.contains(&(call.client.as_str(), call.seq)) => Fate::SavedAgain,
            Some(true) => Fate::Kept,
            Some(false) => Fate::WrongText,
            None => Fate::Missing,
        },
    });
    Some(writes.collect())
}

fn is_from_old(evidence: &Evidence, call: &Call) -> bool {
    evidence.called_off || evidence.power_off_ns.is_some_and(|off| call.end_ns < off)
}

/// The writes that were lost with the old copy, but are there all the same, because an earlier attempt of the same client
/// reached the new copy late. After a network cut, attempts can be on their way for many seconds.
///
/// Such a write is lost like any other. It only looks as if it had survived. The new copy gave it another index than the
/// client was told, and that alone could also be damage. So everything has to fit: the old copy confirmed it, the snapshot
/// need not hold it, and there was an attempt before that got no answer.
pub(super) fn came_late(evidence: &Evidence) -> HashSet<(&str, u64)> {
    let stored = evidence.stored.iter().flatten();
    let stored: HashSet<_> = stored.map(|write| (write.client.as_str(), write.seq, write.index)).collect();
    let there: HashSet<_> = stored.iter().map(|(client, seq, _)| (*client, *seq)).collect();
    let (mut unanswered, mut late) = (HashSet::new(), HashSet::new());
    for call in &evidence.calls {
        let write = (call.client.as_str(), call.seq);
        match call.answer {
            Answer::Unknown => drop(unanswered.insert(write)),
            Answer::Confirmed { index } => {
                let may_be_lost = evidence.snapshot_ns.is_some_and(|began| call.end_ns >= began);
                let elsewhere = there.contains(&write) && !stored.contains(&(write.0, write.1, index));
                if unanswered.contains(&write) && is_from_old(evidence, call) && may_be_lost && elsewhere {
                    late.insert(write);
                }
            }
            // This attempt certainly wrote nothing.
            Answer::Failed => {}
        }
    }
    late
}

impl Write<'_> {
    pub(super) fn lost(&self) -> bool {
        self.fate != Fate::Kept
    }

    pub(super) fn missing(&self) -> bool {
        self.fate == Fate::Missing
    }
}

/// Such as "write 41 of c3 is missing".
impl fmt::Display for Write<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fate = match self.fate {
            Fate::Kept => "is there",
            Fate::Missing => "is missing",
            Fate::SavedAgain => "was lost, and an earlier attempt of it came late",
            Fate::WrongText => "has the wrong text",
        };
        write!(f, "write {} of {} {fate}", self.seq, self.client)
    }
}
