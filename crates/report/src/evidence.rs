//! The data behind the control room's evidence view, which must work with no cluster running.

use jiff::Timestamp;
use serde::Serialize;

use crate::read::{BrokenOff, Run, Saved};

#[derive(Serialize)]
struct Evidence<'a> {
    counted_from: Timestamp,
    /// Every saved run, oldest first, counted or not.
    runs: &'a [Run],
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    broken_off: &'a [BrokenOff],
}

/// Holds no time of its own, so the same runs always give the same file.
pub fn json(saved: &Saved, counted_from: Timestamp) -> String {
    let evidence = Evidence { counted_from, runs: &saved.runs, broken_off: &saved.broken_off };
    let mut text = serde_json::to_string_pretty(&evidence).expect("plain data always serializes");
    text.push('\n');
    text
}
