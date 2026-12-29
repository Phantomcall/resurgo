//! What a run is going to do. It is worked out before anything starts, so that `quorum replay` can do the same again.

use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use super::complain::advise;
use super::harder::{Event, Second};
use crate::keep::Folder;
use crate::lab::other_worker;

/// The fault begins this long after the load, at the earliest and at the latest. Snapshots are 5 seconds apart, so over
/// many seeds the cuts fall anywhere between two of them.
const EARLIEST_MS: u64 = 10_000;
const LATEST_MS: u64 = 20_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    /// The run's name, and its folder's.
    pub run: String,
    pub fault: Fault,
    pub strict: bool,
    pub seed: u64,
    /// The version of Resurgo that is tested.
    pub commit: String,
    /// The worker that the machine starts on, and that the fault hits.
    pub worker: String,
    /// How long after the load began the fault begins. It follows from the seed.
    pub fault_after_ms: u64,
    pub load: Load,
    /// What else goes wrong, in one of the harder cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second: Option<Second>,
    /// The run that this one repeats, if it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay_of: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    Power,
    Network,
    Pause,
}

/// What the load clients do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Load {
    pub clients: usize,
    /// How long a client waits for an answer.
    pub timeout_ms: u64,
    /// The longest wait after a confirmed write.
    pub pause_ms: u64,
    pub value_bytes: usize,
}

impl Plan {
    pub fn new(run: String, fault: Fault, strict: bool, seed: u64, commit: String) -> Self {
        Self {
            run,
            fault,
            strict,
            seed,
            commit,
            worker: "worker-0".into(),
            fault_after_ms: fault_after_ms(seed),
            // About 16 writes a second. That is enough to see a loss, and keeps a run's files small enough for git.
            // After a cut, a client waits for an answer that never comes, so the time limit is short. The strict proxy
            // does answer: it holds a reply on purpose, and drops it once there is a new copy. That makes each client
            // slower, and there is a new snapshot every half second. So it takes more of them, or in some runs no write
            // is at risk at the moment of the fault, and then nobody knows whether the proxy is any good.
            load: Load {
                clients: if strict { 24 } else { 8 },
                timeout_ms: if strict { 60_000 } else { 2_000 },
                pause_ms: 1_000,
                value_bytes: 64,
            },
            second: None,
            replay_of: None,
        }
    }

    /// The workers that this run does something to. Any machine on them suffers from it.
    pub fn hits(&self) -> Vec<&str> {
        let both = self.second.is_some_and(|second| second.event == Event::NewWorkerDies);
        let new = both.then(|| other_worker(&self.worker));
        [self.worker.as_str()].into_iter().chain(new).collect()
    }

    /// The plan of a saved run. It has to be that run's own, because things are removed and repeated by what it says.
    pub fn of(folder: &Folder) -> Result<Self> {
        Self::read(folder).map_err(|error| advise(error, "choose another run. This shows them: ls results/"))
    }

    fn read(folder: &Folder) -> Result<Self> {
        let text = folder.read(Folder::PLAN)?.with_context(|| format!("run {} has no plan", folder.run()))?;
        let plan: Self =
            serde_json::from_str(&text).with_context(|| format!("cannot read run {}'s plan", folder.run()))?;
        ensure!(plan.run == folder.run(), "the plan in run {}'s folder belongs to run {}", folder.run(), plan.run);
        Ok(plan)
    }
}

/// When the fault begins, in milliseconds after the load. The same seed always gives the same moment.
pub fn fault_after_ms(seed: u64) -> u64 {
    EARLIEST_MS + mix(seed) % (LATEST_MS - EARLIEST_MS + 1)
}

/// Turns seeds that are close, such as 7 and 8, into numbers that are not. This is SplitMix64, written out because a
/// library may change what it gives for a seed, and then an old run could not be repeated.
pub(super) fn mix(seed: u64) -> u64 {
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
