//! What one run recorded. The judge sees this and nothing else.

use crate::history::Call;
use crate::stored::Stored;

/// The evidence of one run. What nobody could record is `None`, and then the judge can't pass a promise that needs it.
///
/// Every time is in nanoseconds since 1970 on the host's clock, as in the history.
#[derive(Clone, Debug)]
pub struct Evidence {
    /// Whether the run was in strict mode.
    pub strict: bool,
    /// What the clients were told, in the order of the history.
    pub calls: Vec<Call>,
    /// The service's whole log, read once the clients were done.
    pub stored: Option<Vec<Stored>>,
    /// When the fault began.
    pub fault_ns: u64,
    /// When the old worker's power-off was confirmed. The new copy starts only after it.
    pub power_off_ns: Option<u64>,
    /// When the snapshot that was restored began. Virtax says it by ctl-0's clock, so it has to be corrected first.
    pub snapshot_ns: Option<u64>,
    /// `started_at` from `GET /memory`, before the fault and after the recovery. It changes when the service restarts.
    pub started_before: Option<String>,
    pub started_after: Option<String>,
}
