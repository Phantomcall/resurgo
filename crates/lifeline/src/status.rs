//! What `resurgo status` and the status API say. Both read it here, so that they never disagree.

use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow};

use crate::cluster::{Cluster, Failure, Phase, Point};
use crate::config::Config;
use crate::journal::{Journal, Recovery};
use crate::recover::usable;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// It runs, and has a snapshot to come back from.
    Protected,
    Unprotected,
    Recovering,
    /// Someone has to act, see [`MachineStatus::problem`].
    Failed,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Protected => "protected",
            Self::Unprotected => "unprotected",
            Self::Recovering => "recovering",
            Self::Failed => "failed",
        }
    }
}

/// What went wrong, and what a person should do now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub reason: String,
    pub advice: String,
}

#[derive(Clone, Debug)]
pub struct MachineStatus {
    pub name: String,
    /// None when it is on no worker, or when a recovery failed after the machine's record was removed.
    pub worker: Option<String>,
    pub state: State,
    /// The newest ready point.
    pub newest: Option<Point>,
    /// Only when the state is [`State::Failed`].
    pub problem: Option<Problem>,
}

#[derive(Clone, Debug)]
pub struct Status {
    /// Every machine that has the label or an open recovery, by name.
    pub machines: Vec<MachineStatus>,
    /// Every saved recovery, oldest first.
    pub recoveries: Vec<Recovery>,
}

impl Status {
    /// Changes nothing, so it can be asked while Lifeline runs and while it does not.
    pub async fn read(cluster: &impl Cluster, config: &Config) -> Result<Self> {
        // Opening a journal makes its directory.
        let dir = config.state_dir.join("recoveries");
        let recoveries = match dir.try_exists().with_context(|| format!("cannot read {}", dir.display()))? {
            true => Journal::open(&config.state_dir)?.load()?,
            false => Vec::new(),
        };
        let latest: BTreeMap<_, _> =
            recoveries.iter().filter(|one| !one.refused).map(|one| (one.machine.as_str(), one)).collect();
        let ask = |what: &'static str| move |why: Failure| anyhow!("{why}").context(what);
        let machines = cluster.machines().await.map_err(ask("cannot list the machines"))?;
        let mut rows = BTreeMap::new();
        for machine in machines.iter().filter(|machine| machine.is_protected()) {
            rows.insert(machine.name.as_str(), Some(machine));
        }
        // A recovery that failed late has no machine to show for it.
        for one in latest.values().filter(|one| one.is_running() || one.blocks()) {
            rows.entry(&one.machine).or_insert(None);
        }

        let mut machines = Vec::new();
        for (name, machine) in rows {
            let points = cluster.points(name).await.map_err(ask("cannot list the snapshots"))?;
            let newest = usable(points).into_iter().next();
            let last = latest.get(name);
            let state = match last {
                Some(one) if one.is_running() => State::Recovering,
                Some(one) if one.blocks() => State::Failed,
                _ if newest.is_some() && machine.is_some_and(|machine| machine.phase == Phase::Running) => {
                    State::Protected
                }
                _ => State::Unprotected,
            };
            let problem = last
                .filter(|one| one.blocks())
                .map(|one| Problem { reason: one.reason.clone().unwrap_or_default(), advice: one.advice() });
            let worker = machine.and_then(|machine| machine.worker.clone());
            machines.push(MachineStatus { name: name.to_owned(), worker, state, newest, problem });
        }
        Ok(Self { machines, recoveries })
    }
}
