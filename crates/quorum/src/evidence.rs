//! What one run recorded. The judge sees this and nothing else.

use serde::{Deserialize, Serialize};

use crate::history::Call;
use crate::stored::Stored;

/// The evidence of one run. What nobody could record is `None` or empty, and then the judge can't pass a promise that
/// needs it.
///
/// Every time is in nanoseconds since 1970 on the host's clock, as in the history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Evidence {
    /// Whether the run was in strict mode.
    pub strict: bool,
    /// When the fault began.
    pub fault_ns: u64,
    /// When the old worker's power-off was confirmed. The new copy starts only after it. If a new copy's worker died too,
    /// this is when that one's was.
    pub power_off_ns: Option<u64>,
    /// The last moment at which the old worker was certainly still on, after the fault. `None` after a power cut.
    pub still_on_ns: Option<u64>,
    /// When Lifeline began to start the new copy. This is its own word, so it can only be used against it.
    pub restoring_ns: Option<u64>,
    /// When the snapshot that was restored began. Virtax says it by ctl-0's clock, so it has to be corrected first.
    pub snapshot_ns: Option<u64>,
    /// The old worker, once its power was on again.
    pub returned: Option<Returned>,
    /// Whether Lifeline called the recovery off, because the old worker was back before anybody cut its power. Then there
    /// never was a new copy, and the old one goes on.
    pub called_off: bool,
    /// Whether both workers were off, so that a person had to turn one on before anything could be restored.
    pub helped: bool,
    /// What the clients were told, in the order of the history.
    pub calls: Vec<Call>,
    /// Writes sent straight to the old copy's address, by a client of their own: before the fault, and after the old
    /// worker was back. The new copy has the same address, so an answer alone doesn't say who gave it.
    pub direct: Vec<Call>,
    /// The probe's requests for `GET /memory`, in the order they were sent.
    pub probes: Vec<Probe>,
    /// The service's whole log, read after the last write of all.
    pub stored: Option<Vec<Stored>>,
}

impl Evidence {
    /// From when on every answer has to come from the copy that goes on. That is the new one, once the old one's power is
    /// off. If the recovery was called off, there is only the old one.
    pub(crate) fn one_copy_from_ns(&self) -> Option<u64> {
        if self.called_off { Some(self.fault_ns) } else { self.power_off_ns }
    }

    /// What is wrong with the times, if they can't all be true. Then our own record is damaged, and it proves nothing.
    pub(crate) fn contradiction(&self) -> Option<&'static str> {
        let off = self.power_off_ns?;
        if off < self.fault_ns {
            return Some("The times contradict each other: the power-off is before the fault.");
        }
        if self.snapshot_ns.is_some_and(|began| began > off) {
            return Some("The times contradict each other: the restored snapshot began after the power-off.");
        }
        if self.returned.is_some_and(|returned| returned.back_ns < off) {
            return Some("The times contradict each other: the old worker was back before its power-off.");
        }
        None
    }
}

/// One request of the probe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probe {
    pub start_ns: u64,
    pub end_ns: u64,
    /// The `started_at` of a good answer. It changes when the service restarts. `None` if there was no good answer.
    pub started_at: Option<String>,
}

/// The old worker after its power was on again. By then, virtax sees it as healthy and had time to start a machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Returned {
    pub back_ns: u64,
    /// How many machines its kernel runs that weren't there before the run. Virtax's own list isn't proof: it says what
    /// should be there.
    pub machines: u64,
    /// The same for both workers together, so with the copy that goes on. Runs from before 29 December don't have it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copies: Option<u64>,
}
