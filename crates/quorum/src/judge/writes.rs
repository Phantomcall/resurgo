//! Looks up every write that a client was told is saved in what the service still has.

use std::collections::HashMap;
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
    let confirmed = calls.iter().filter(|call| matches!(call.answer, Answer::Confirmed { .. }));
    let writes = confirmed.map(|call| Write {
        client: &call.client,
        seq: call.seq,
        sent_ns: call.start_ns,
        confirmed_ns: call.end_ns,
        from_old: evidence.power_off_ns.is_some_and(|off| call.end_ns < off),
        fate: match intact.get(&(call.client.as_str(), call.seq)) {
            Some(true) => Fate::Kept,
            Some(false) => Fate::WrongText,
            None => Fate::Missing,
        },
    });
    Some(writes.collect())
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
            Fate::WrongText => "has the wrong text",
        };
        write!(f, "write {} of {} {fate}", self.seq, self.client)
    }
}
