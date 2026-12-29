//! Reads in Lifeline's log when each snapshot was ready, and how long it took. This is no verdict about Lifeline: it shows
//! that there were snapshots while we measured, or else the numbers would say nothing about their cost.

use anyhow::{Context, Result};
use jiff::Timestamp;

/// What Lifeline writes when a snapshot is ready.
pub const READY: &str = "snapshot ready";
/// How long that took. A number follows.
pub const TOOK: &str = " ms=";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// On the host's clock, as all our times.
    pub ready_ns: u64,
    pub took_ms: u64,
}

pub fn read(log: &str) -> Result<Vec<Snapshot>> {
    let ready = log.lines().filter(|line| line.contains(READY));
    ready
        .map(|line| snapshot(line).with_context(|| format!("cannot read this line of Lifeline's log: {line}")))
        .collect()
}

fn snapshot(line: &str) -> Option<Snapshot> {
    let at: Timestamp = line.split_whitespace().next()?.parse().ok()?;
    let (_, took) = line.split_once(TOOK)?;
    Some(Snapshot {
        ready_ns: at.as_nanosecond().try_into().ok()?,
        took_ms: took.split_whitespace().next()?.parse().ok()?,
    })
}
