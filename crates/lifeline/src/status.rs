//! What `resurgo status` and the status API say. Both read it here, so that they never disagree.

use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow};

use crate::cluster::{Cluster, Failure, PROTECT, Phase, Point};
use crate::config::Config;
use crate::journal::{Journal, Recovery};
use crate::recover::{usable, without_left_behind};
use crate::room;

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
    /// None when it is on no worker, when a recovery failed after the machine's record was removed, or when several
    /// machines have this name.
    pub worker: Option<String>,
    pub state: State,
    /// The newest ready point.
    pub newest: Option<Point>,
    /// Why it is [`State::Failed`], or [`State::Unprotected`] when it shares its name. On a protected machine, it is
    /// [`Status::no_replies`].
    pub problem: Option<Problem>,
    /// Why it could not come back if its worker died now. It can be protected all the same: snapshots go on.
    pub no_room: Option<Problem>,
}

#[derive(Clone, Debug)]
pub struct Status {
    /// Every machine that has the label or an open recovery, by name.
    pub machines: Vec<MachineStatus>,
    /// Why strict mode releases no reply at all, so that every client waits for nothing.
    pub no_replies: Option<Problem>,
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
        // At once: the status API reads this five times a second, and gives each read less than a second.
        let (machines, workers) = tokio::join!(cluster.machines(), cluster.workers());
        let mut machines = machines.map_err(ask("cannot list the machines"))?;
        without_left_behind(&mut machines, latest.values().copied());
        let workers = workers.map_err(ask("cannot list the workers"))?;
        let protected: Vec<_> = machines.iter().filter(|machine| machine.is_protected()).collect();
        // As in `Engine::snapshot`: one that cannot be protected counts too.
        let mut names: Vec<_> = protected.iter().map(|machine| machine.name.as_str()).collect();
        names.sort_unstable();
        let no_replies = (config.strict && names.len() > 1).then(|| Problem {
            reason: format!(
                "strict mode covers one protected machine, and there are {} ({}), so no client gets a reply",
                names.len(),
                names.join(", ")
            ),
            advice: format!("take the label {PROTECT} off all but one"),
        });
        let mut rows = BTreeMap::new();
        let mut same_name: BTreeMap<_, usize> = BTreeMap::new();
        for machine in &protected {
            rows.insert(machine.name.as_str(), Some(*machine));
            *same_name.entry(machine.name.as_str()).or_default() += 1;
        }
        // Lifeline restores none of those that share a name, so they take no room.
        let alone: Vec<_> = protected.into_iter().filter(|machine| same_name[machine.name.as_str()] == 1).collect();
        let no_room = room::lacking(&workers, &alone);
        // A recovery that failed late has no machine to show for it.
        for one in latest.values().filter(|one| one.is_running() || one.blocks()) {
            rows.entry(&one.machine).or_insert(None);
        }

        let points = futures_util::future::join_all(rows.keys().map(|name| cluster.points(name))).await;
        let mut machines = Vec::new();
        for ((name, machine), points) in rows.into_iter().zip(points) {
            let points = points.map_err(ask("cannot list the snapshots"))?;
            let newest = usable(points).into_iter().next();
            let last = latest.get(name);
            // Lifeline protects none of them, because it could not tell their snapshots apart.
            let shared = same_name.get(name).copied().filter(|count| *count > 1);
            let state = match last {
                Some(one) if one.is_running() => State::Recovering,
                Some(one) if one.blocks() => State::Failed,
                _ if shared.is_some() => State::Unprotected,
                _ if newest.is_some() && machine.is_some_and(|machine| machine.phase == Phase::Running) => {
                    State::Protected
                }
                _ => State::Unprotected,
            };
            let failed = last
                .filter(|one| one.blocks())
                .map(|one| Problem { reason: one.reason.clone().unwrap_or_default(), advice: one.advice() });
            let problem = match (state, shared) {
                (State::Unprotected, Some(count)) => Some(Problem {
                    reason: format!("{count} protected machines have this name, so Lifeline protects none of them"),
                    advice: format!("rename all but one, or take the label {PROTECT} off them"),
                }),
                (State::Protected, _) => no_replies.clone(),
                _ => failed,
            };
            let machine = machine.filter(|_| shared.is_none());
            let no_room = machine.filter(|_| state != State::Recovering).and_then(|one| no_room.get(one.id.as_str()));
            let worker = machine.and_then(|machine| machine.worker.clone());
            let no_room = no_room.cloned();
            machines.push(MachineStatus { name: name.to_owned(), worker, state, newest, problem, no_room });
        }
        Ok(Self { machines, no_replies, recoveries })
    }
}
