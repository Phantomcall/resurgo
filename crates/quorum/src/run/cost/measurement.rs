//! What one measurement is going to do. It is saved before anything starts.

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use super::series::One;
use crate::keep::Folder;
use crate::run::plan::{Fault, Load, Plan};

/// The first seconds don't count: the clients connect, and the machine's disk is new.
const WARM_UP_MS: u64 = 5_000;
/// Long enough for six snapshots, which are 5 seconds apart without strict mode.
const MEASURED_MS: u64 = 30_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Case {
    /// The machine alone. Nobody takes snapshots.
    Without,
    /// Lifeline protects it.
    With,
    /// Lifeline protects it, and no write is confirmed before a snapshot has it.
    Strict,
}

impl Case {
    pub const ALL: [Self; 3] = [Self::Without, Self::With, Self::Strict];

    pub fn name(self) -> &'static str {
        match self {
            Self::Without => "without Resurgo",
            Self::With => "with Resurgo",
            Self::Strict => "strict mode",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measurement {
    /// Its name, and its folder's. It looks like a run's, so everything that finds a run's things finds these too.
    pub run: String,
    pub case: Case,
    pub round: u32,
    /// The version of Resurgo that is measured.
    pub commit: String,
    pub warm_up_ms: u64,
    pub measured_ms: u64,
    pub load: Load,
}

impl Measurement {
    pub fn new(run: String, One { round, clients, case }: One, commit: String) -> Self {
        // The same in all cases, or the clients would be measured too. They don't pause, because a pause would decide how
        // much they write. The time limit is that of a strict run, where a reply can wait for a whole recovery.
        let load = Load { clients, timeout_ms: 60_000, pause_ms: 0, value_bytes: 64 };
        Self { run, case, round, commit, warm_up_ms: WARM_UP_MS, measured_ms: MEASURED_MS, load }
    }

    /// The steps that it shares with a run go by a run's plan. The fault in it never comes.
    pub(in crate::run) fn plan(&self) -> Plan {
        let strict = self.case == Case::Strict;
        Plan { load: self.load, ..Plan::new(self.run.clone(), Fault::Power, strict, 0, self.commit.clone()) }
    }

    pub fn about(&self) -> String {
        format!("{}, {} clients, round {}", self.case.name(), self.load.clients, self.round)
    }

    /// What was saved in this folder. `None` if it is a run's.
    pub(in crate::run) fn of(folder: &Folder) -> Result<Option<Self>> {
        let Some(text) = folder.read(Folder::MEASUREMENT)? else { return Ok(None) };
        let cannot = || format!("cannot read {}", folder.path(Folder::MEASUREMENT).display());
        let measurement: Self = serde_json::from_str(&text).with_context(cannot)?;
        ensure!(measurement.run == folder.run(), "{} belongs to {}", cannot(), measurement.run);
        Ok(Some(measurement))
    }
}
