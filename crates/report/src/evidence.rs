//! The data behind the control room's evidence view, which must work with no cluster running.

use jiff::Timestamp;
use serde::Serialize;

use crate::read::Run;

#[derive(Serialize)]
struct Evidence<'a> {
    counted_from: Timestamp,
    /// Every saved run, oldest first, counted or not.
    runs: &'a [Run],
}

/// Holds no time of its own, so the same runs always give the same file.
pub fn json(runs: &[Run], counted_from: Timestamp) -> String {
    let mut text =
        serde_json::to_string_pretty(&Evidence { counted_from, runs }).expect("plain data always serializes");
    text.push('\n');
    text
}
