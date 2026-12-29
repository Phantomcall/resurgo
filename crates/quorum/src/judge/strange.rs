//! Finds damage in the service's log that no promise is about. A service that does any of this can't be trusted, so it
//! fails the run even when every promise was kept.

use std::collections::{HashMap, HashSet};

use super::writes::came_late;
use crate::evidence::Evidence;
use crate::history::Answer;
use crate::stored::Stored;

/// One line for each kind of damage, with its first case. Without a log, there is nothing to find.
pub(super) fn find(evidence: &Evidence) -> Vec<String> {
    let Some(stored) = evidence.stored.as_deref() else { return Vec::new() };
    let mut possible = HashSet::new();
    let mut told = HashMap::new();
    for call in evidence.calls.iter().chain(&evidence.direct) {
        let write = (call.client.as_str(), call.seq);
        match call.answer {
            Answer::Confirmed { index } => {
                possible.insert(write);
                told.insert(write, index);
            }
            Answer::Unknown => {
                possible.insert(write);
            }
            // This attempt certainly wrote nothing.
            Answer::Failed => {}
        }
    }
    let late = came_late(evidence);
    let mut seen = HashSet::new();
    let mut due = 0;
    let kinds = [
        kind("Not the next index in the log", stored, |write| {
            let expected = std::mem::replace(&mut due, write.index.wrapping_add(1));
            write.index != expected
        }),
        kind("Stored twice", stored, |write| !seen.insert(name(write))),
        kind("Stored, but nobody in this run can have written it", stored, |write| !possible.contains(&name(write))),
        kind("Stored with the wrong text", stored, |write| !write.intact),
        kind("Stored at another index than the client was told", stored, |write| {
            told.get(&name(write)).is_some_and(|index| *index != write.index) && !late.contains(&name(write))
        }),
    ];
    kinds.into_iter().flatten().collect()
}

fn name(write: &Stored) -> (&str, u64) {
    (&write.client, write.seq)
}

/// Such as "Stored twice: write 3 of c1 at index 17, and 2 more."
fn kind<'a>(what: &str, stored: &'a [Stored], is_strange: impl FnMut(&&'a Stored) -> bool) -> Option<String> {
    let strange: Vec<_> = stored.iter().filter(is_strange).collect();
    let first = strange.first()?;
    let more = if strange.len() > 1 { format!(", and {} more", strange.len() - 1) } else { String::new() };
    Some(format!("{what}: write {} of {} at index {}{more}.", first.seq, first.client, first.index))
}
