//! Reads what the service still has: its whole log, asked for after the recovery.
//!
//! A write with the wrong text is not a damaged file. The file is right and the service is wrong, so the write is marked
//! and left to the checks. Refusing it would hide a real failure behind an unreadable file.

use std::collections::HashSet;

use serde::Deserialize;

use crate::damage::{Damage, not_agreed};

/// One write that the service has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub index: u64,
    pub client: String,
    pub seq: u64,
    /// Whether its text is still exactly what the client sent.
    pub intact: bool,
}

/// One write, as the service answers it.
#[derive(Deserialize)]
struct Entry {
    index: u64,
    client: String,
    seq: u64,
    value: String,
}

/// Reads the service's whole log, as `GET /log?from=0` answers it. `file` is its name, for messages, and `value_bytes`
/// is how long the load clients were told to make each text.
pub fn read(file: &str, value_bytes: usize, text: &str) -> Result<Vec<Stored>, Damage> {
    let damage = |place: String, what| Damage { place, what };
    let writes: Vec<Entry> = serde_json::from_str(text)
        .map_err(|error| damage(format!("{file}, column {}", error.column()), not_agreed(&error)))?;
    let mut seen = HashSet::new();
    for (place, write) in (0_u64..).zip(&writes) {
        // The service numbers its writes from 0 without a gap, so another number shows that some are missing here.
        if write.index != place {
            return Err(damage(format!("{file}, write {place}"), format!("it has index {}", write.index)));
        }
        if !seen.insert((&write.client, write.seq)) {
            let what = format!("write {} of {} is stored twice", write.seq, write.client);
            return Err(damage(format!("{file}, write {place}"), what));
        }
    }
    let marked = writes.into_iter().map(|Entry { index, client, seq, value }| {
        let intact = value == sent(&client, seq, value_bytes);
        Stored { index, client, seq, intact }
    });
    Ok(marked.collect())
}

/// The text that a client sends with a write: `<client>-<seq>-`, filled up with `x` to `bytes`. The history doesn't need
/// to hold it, because it follows from the client and the number.
fn sent(client: &str, seq: u64, bytes: usize) -> String {
    let mut text = format!("{client}-{seq}-");
    text.extend(std::iter::repeat_n('x', bytes.saturating_sub(text.len())));
    text
}
