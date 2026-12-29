//! When everything happened in a run. It is saved again whenever something becomes known, so a run that breaks off still
//! says how far it came.

use serde::{Deserialize, Serialize};

use crate::evidence::Returned;
use crate::history::Totals;

/// Every time is in nanoseconds since 1970 on the host's clock, unless it says otherwise.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moments {
    pub fault_ns: Option<u64>,
    pub power_off_ns: Option<u64>,
    /// The last moment at which the old worker was certainly still on. The first 30 runs don't say it.
    pub still_on_ns: Option<u64>,
    /// When the second event was done, in one of the harder cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_ns: Option<u64>,
    /// The old worker, once its power was on again.
    pub returned: Option<Returned>,
    /// The snapshot that was restored.
    pub snapshot: Option<Snapshot>,
    pub clock: Option<Clock>,
    /// Known only once everything that writes a file is done. So it also says that the run came to its end.
    pub counted: Option<Counted>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    /// Its id in virtax.
    pub point: String,
    /// When virtax says that it was made, by ctl-0's clock.
    pub made_ns: u64,
}

/// How ctl-0's clock differs from the host's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Clock {
    /// Less than zero when ctl-0's clock is behind.
    pub ahead_ns: i64,
    /// How wrong that can be, either way.
    pub within_ns: u64,
}

/// How many lines each file has to have. A file that lost its end can look whole, and only this shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counted {
    /// What the load clients counted themselves.
    pub clients: Totals,
    pub direct: Totals,
    pub probes: u64,
}

impl Snapshot {
    /// The earliest moment that it can have begun, by the host's clock. A write confirmed before that is in it for
    /// certain. One confirmed a little later may be missing without any promise being broken.
    pub fn began_ns(&self, clock: Clock) -> u64 {
        let began = i128::from(self.made_ns) - i128::from(clock.ahead_ns) - i128::from(clock.within_ns);
        began.clamp(0, i128::from(u64::MAX)) as u64
    }
}
