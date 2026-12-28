//! Reads what the service still has: its whole log, asked for after the recovery.
//!
//! A write with the wrong text is not a damaged file, and neither is one that is stored twice or an index that is
//! missing. The file is right and the service is wrong, so they are left to the judge. Refusing them would hide a real
//! failure behind an unreadable file. A file that was cut off is noticed all the same, because its end is missing.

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
    let damage = |error: serde_json::Error| Damage {
        place: format!("{file}, column {}", error.column()),
        what: not_agreed(&error),
    };
    let writes: Vec<Entry> = serde_json::from_str(text).map_err(damage)?;
    let marked = writes.into_iter().map(|Entry { index, client, seq, value }| {
        let intact = value == sent(&client, seq, value_bytes);
        Stored { index, client, seq, intact }
    });
    Ok(marked.collect())
}

/// The text that a client sends with a write: `<client>-<seq>-`, filled up with `x` to `bytes`. The history doesn't need
/// to hold it, because it follows from the client and the number.
pub(crate) fn sent(client: &str, seq: u64, bytes: usize) -> String {
    let mut text = format!("{client}-{seq}-");
    text.extend(std::iter::repeat_n('x', bytes.saturating_sub(text.len())));
    text
}
