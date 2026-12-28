//! Counts the calls, to compare with what the clients counted themselves.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::call::Answer;

/// How many calls ended in each way. The load clients count them too, and say so when they are done.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Totals {
    pub confirmed: u64,
    pub failed: u64,
    pub unknown: u64,
}

impl Totals {
    pub fn add(&mut self, answer: Answer) {
        match answer {
            Answer::Confirmed { .. } => self.confirmed += 1,
            Answer::Failed => self.failed += 1,
            Answer::Unknown => self.unknown += 1,
        }
    }
}

impl fmt::Display for Totals {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} confirmed, {} failed, {} unknown", self.confirmed, self.failed, self.unknown)
    }
}
