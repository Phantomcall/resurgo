//! What we say about evidence that cannot be used.

use std::fmt;

/// Evidence that cannot be used: where it is wrong, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damage {
    pub place: String,
    pub what: String,
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.place, self.what)
    }
}

impl std::error::Error for Damage {}

/// What is wrong with the format, without the position that serde adds: `Damage` says where it is.
pub(crate) fn not_agreed(error: &serde_json::Error) -> String {
    let said = error.to_string();
    let what = said.rsplit_once(" at line ").map_or(said.as_str(), |(what, _)| what);
    format!("not in the agreed format: {what}")
}
