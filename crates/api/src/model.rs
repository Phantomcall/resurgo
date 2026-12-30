//! What the status API answers. The field names are a contract with the control room: section 8 of the PRD, and
//! `web/src/live/contract.ts`, which adds `last_heard_at` for each worker and `reason`, `may_retry`, `refused` and
//! `called_off` for each recovery. Times are RFC 3339 in UTC. A missing value is `null`, never left out.

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// Everything the API knows at one moment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    pub status: Status,
    /// Newest first.
    pub recoveries: Vec<Recovery>,
}

/// `GET /v1/status`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub machines: Vec<Machine>,
    pub workers: Vec<Worker>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    /// `null` while it is on no server: when it is stopped, and between its old copy and its new one.
    pub worker: Option<String>,
    pub state: MachineState,
    pub last_ready_point: Option<String>,
    pub last_ready_at: Option<Timestamp>,
    pub strict: bool,
    pub warning: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MachineState {
    Protected,
    Unprotected,
    Recovering,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Worker {
    pub name: String,
    /// What virtax says. It needs 7 to 15 seconds to notice that a server is gone.
    pub health: Health,
    pub power: Power,
    /// When the server last answered Resurgo's own check, once a second. A server can answer while its virtax
    /// program hangs.
    pub last_heard_at: Option<Timestamp>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Health {
    Alive,
    Dead,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Power {
    On,
    Off,
    Unknown,
}

/// One entry of `GET /v1/recoveries`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recovery {
    pub id: String,
    pub machine: String,
    /// `null` for a restore by hand of a machine that Lifeline doesn't know.
    pub from: Option<String>,
    pub to: Option<String>,
    pub point: Option<String>,
    pub result: Outcome,
    /// Why it failed, in Lifeline's words.
    pub reason: Option<String>,
    /// It failed, but nobody has to act: Lifeline goes on by itself.
    pub may_retry: bool,
    /// A restore by hand that was turned down before anything was done.
    pub refused: bool,
    /// The server was alive again before its power was cut, so the machine was left there.
    pub called_off: bool,
    /// Nothing was tried: Lifeline saw that the machine had started again without its memory. `point` is its last
    /// good snapshot.
    pub restarted: bool,
    /// In strict mode: what the new copy was told again, because its snapshot was older. Else `null`.
    pub heard: Option<Heard>,
    pub steps: Vec<StepAt>,
}

/// The writes that came after the restored snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub writes: u64,
    /// How many of them the new copy answered in another way than the old one had.
    pub differed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Running,
    Done,
    Failed,
}

/// Lifeline saves a step before it does it, so `at` is when the step began. For `done`, it is the end.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepAt {
    pub step: Step,
    pub at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Suspected,
    Fencing,
    Choosing,
    Retiring,
    Restoring,
    Rerouting,
    Done,
}

impl Step {
    pub const ALL: [Step; 7] =
        [Self::Suspected, Self::Fencing, Self::Choosing, Self::Retiring, Self::Restoring, Self::Rerouting, Self::Done];

    pub fn name(self) -> &'static str {
        match self {
            Self::Suspected => "suspected",
            Self::Fencing => "fencing",
            Self::Choosing => "choosing",
            Self::Retiring => "retiring",
            Self::Restoring => "restoring",
            Self::Rerouting => "rerouting",
            Self::Done => "done",
        }
    }
}

/// One message of `GET /v1/events`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    pub at: Timestamp,
    pub kind: Kind,
    pub machine: Option<String>,
    pub worker: Option<String>,
    pub recovery: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    SnapshotReady,
    WorkerHealth,
    RecoveryStep,
    Alert,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::SnapshotReady => "snapshot_ready",
            Self::WorkerHealth => "worker_health",
            Self::RecoveryStep => "recovery_step",
            Self::Alert => "alert",
        }
    }
}
