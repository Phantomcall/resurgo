//! Works out the numbers of one measurement from what the clients were told. It has no clock and asks nobody.

use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

use super::measurement::{Case, Measurement};
use super::snapshots::Snapshot;
use super::table::number;
use crate::history::{Answer, Call};

const SECOND_NS: u64 = 1_000_000_000;

/// All of it is about the measured time only, without the warm-up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Figures {
    pub measurement: Measurement,
    /// When the measured time began, in nanoseconds since 1970 on the host's clock.
    pub from_ns: u64,
    /// Confirmed ones.
    pub writes_per_second: f64,
    /// How many were confirmed in each second. A slow moment of the host shows here.
    pub each_second: Vec<u64>,
    /// How long the clients waited for a confirmation.
    pub reply_ms: Replies,
    /// Attempts that failed, or that nobody answered.
    pub not_confirmed: u64,
    /// How many snapshots became ready, and how long the middle one took. `None` without any.
    pub snapshots: u64,
    pub snapshot_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Replies {
    /// Half of them were faster.
    pub median: f64,
    /// 99 of 100 were faster.
    pub p99: f64,
    pub longest: f64,
}

impl Figures {
    /// An error if they would say nothing about this case.
    pub fn new(measurement: Measurement, from_ns: u64, calls: &[Call], snapshots: &[Snapshot]) -> Result<Self> {
        let measured_ns = measurement.measured_ms * 1_000_000;
        let during = |at_ns: u64| (from_ns..from_ns + measured_ns).contains(&at_ns);
        let (confirmed, others): (Vec<_>, Vec<_>) = calls
            .iter()
            .filter(|call| during(call.end_ns))
            .partition(|call| matches!(call.answer, Answer::Confirmed { .. }));
        ensure!(!confirmed.is_empty(), "no write was confirmed in the measured time");

        let mut each_second = vec![0; measured_ns.div_ceil(SECOND_NS) as usize];
        let mut replies_ns = Vec::with_capacity(confirmed.len());
        for call in &confirmed {
            each_second[((call.end_ns - from_ns) / SECOND_NS) as usize] += 1;
            replies_ns.push(call.end_ns.saturating_sub(call.start_ns));
        }
        replies_ns.sort_unstable();
        let reply = |percent| (share(&replies_ns, percent) as f64 / 10_000.0).round() / 100.0;

        let mut took: Vec<_> =
            snapshots.iter().filter(|snapshot| during(snapshot.ready_ns)).map(|snapshot| snapshot.took_ms).collect();
        took.sort_unstable();
        match measurement.case {
            Case::Without => ensure!(took.is_empty(), "somebody took snapshots, so this isn't the machine alone"),
            Case::With | Case::Strict => {
                ensure!(
                    !took.is_empty(),
                    "no snapshot was ready in the measured time, so this doesn't show their cost"
                );
            }
        }
        let seconds = measured_ns as f64 / SECOND_NS as f64;
        Ok(Self {
            from_ns,
            writes_per_second: (confirmed.len() as f64 / seconds * 10.0).round() / 10.0,
            each_second,
            reply_ms: Replies { median: reply(50), p99: reply(99), longest: reply(100) },
            not_confirmed: others.len() as u64,
            snapshots: took.len() as u64,
            snapshot_ms: (!took.is_empty()).then(|| share(&took, 50)),
            measurement,
        })
    }

    pub fn about(&self) -> String {
        let snapshots = match self.snapshot_ms {
            Some(ms) => format!("{} snapshots, usually {ms} ms each", self.snapshots),
            None => "no snapshots".into(),
        };
        let (writes, reply) = (number(self.writes_per_second), number(self.reply_ms.median));
        format!("{writes} writes a second, a reply usually after {reply} ms, {snapshots}")
    }
}

/// The smallest value that this many percent of all don't exceed. They have to be sorted, and there has to be one.
fn share(sorted: &[u64], percent: usize) -> u64 {
    sorted[(sorted.len() * percent).div_ceil(100).max(1) - 1]
}
