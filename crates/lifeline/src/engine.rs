//! The loop behind `resurgo run`: it watches workers and machines, and starts and stops everything else.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::Instant;

use crate::cluster::*;
use crate::detect::{AWAY, Detector};
use crate::journal::{Outcome, Recovery, Step, StepAt};
use crate::power::Power;
use crate::recover::{self, Context};
use crate::room;
use crate::snapshots::{self, Restarted};
use crate::watch;

const LOOK_EVERY: Duration = Duration::from_millis(500);
const LOOK_LIMIT: Duration = Duration::from_secs(3);
// Otherwise slow answers would look like an absence, and no worker would ever be found dead.
const _: () = assert!(LOOK_EVERY.as_millis() + LOOK_LIMIT.as_millis() < AWAY.as_millis());

/// What was warned about when strict mode covers more than one machine.
const STRICT: &str = "strict";

/// `resurgo restore`, as it is handed to a running Lifeline.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub machine: String,
    pub point: Option<String>,
}

impl Request {
    /// An older request is not carried out: whoever asked has been told that it failed.
    pub const VALID: Duration = Duration::from_secs(20);

    pub fn dir(state_dir: &Path) -> PathBuf {
        state_dir.join("requests")
    }
}

pub struct Engine<C, P> {
    context: Arc<Context<C, P>>,
    detector: Detector,
    /// The newest recovery of each machine, by name.
    latest: BTreeMap<String, Recovery>,
    /// What was the newest before that one, in case it is refused.
    before: BTreeMap<String, Recovery>,
    /// Older ones whose old copy virtax still lists, because its worker has not come back since.
    behind: Vec<Recovery>,
    running: JoinSet<Recovery>,
    /// The snapshot loop of each machine, by name, with the machine's id and whether it is in strict mode.
    snapshots: BTreeMap<String, (String, bool, JoinHandle<Restarted>)>,
    warned: BTreeSet<String>,
    no_room: room::Watch,
    /// Asks each worker's server whether it is there, by the worker's name, with its address.
    eyes: BTreeMap<String, (String, JoinHandle<()>)>,
    /// Removes what recoveries left behind, by the machine's id.
    tidying: BTreeMap<String, JoinHandle<()>>,
}

impl<C, P> Drop for Engine<C, P> {
    fn drop(&mut self) {
        for (.., task) in self.snapshots.values() {
            task.abort();
        }
        for task in self.eyes.values().map(|(_, task)| task).chain(self.tidying.values()) {
            task.abort();
        }
    }
}

impl<C: Cluster, P: Power> Engine<C, P> {
    /// Reads the saved recoveries and carries on with the unfinished ones.
    pub fn start(context: Arc<Context<C, P>>) -> Result<Self> {
        let mut engine = Self {
            detector: Detector::new(context.started, context.config.confirm_after),
            latest: BTreeMap::new(),
            before: BTreeMap::new(),
            behind: Vec::new(),
            running: JoinSet::new(),
            snapshots: BTreeMap::new(),
            warned: BTreeSet::new(),
            no_room: room::Watch::default(),
            eyes: BTreeMap::new(),
            tidying: BTreeMap::new(),
            context,
        };
        for recovery in engine.context.journal.load()? {
            if recovery.is_running() {
                tracing::warn!(recovery = recovery.id, step = recovery.step().name(), "carrying on after a restart");
                engine.running.spawn(recover::carry_on(engine.context.clone(), recovery.clone()));
            }
            if !recovery.refused {
                engine.make_latest(recovery);
            }
        }
        Ok(engine)
    }

    fn make_latest(&mut self, recovery: Recovery) {
        let name = recovery.machine.clone();
        match self.latest.insert(name.clone(), recovery) {
            Some(last) => {
                self.behind.extend(Some(last.clone()).filter(|last| last.left_behind));
                self.before.insert(name, last)
            }
            None => self.before.remove(&name),
        };
    }

    pub async fn run(mut self) {
        let mut ticks = tokio::time::interval(LOOK_EVERY);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut unseen = 0;
        let context = self.context.clone();
        loop {
            tokio::select! {
                _ = ticks.tick() => {}
                () = context.watch.found.notified() => {}
            }
            match self.look().await {
                Ok(()) => {
                    if unseen > 1 {
                        tracing::info!("the cluster is in sight again");
                    }
                    unseen = 0;
                }
                Err(why) => {
                    unseen += 1;
                    // A single lost answer is nothing to wake someone for.
                    if unseen == 2 {
                        tracing::error!("ALERT: cannot see the cluster, so a dead worker goes unnoticed: {why}");
                    }
                }
            }
        }
    }

    async fn look(&mut self) -> Result<(), String> {
        while let Some(ended) = self.running.try_join_next() {
            match ended {
                Ok(recovery) if recovery.refused => match self.before.remove(&recovery.machine) {
                    Some(last) => {
                        self.behind.retain(|one| one.id != last.id);
                        self.latest.insert(recovery.machine, last);
                    }
                    None => drop(self.latest.remove(&recovery.machine)),
                },
                Ok(recovery) => drop(self.latest.insert(recovery.machine.clone(), recovery)),
                Err(error) => tracing::error!("ALERT: a recovery crashed. Restart Lifeline to carry on: {error}"),
            }
        }

        self.restarted().await;

        let cluster = &self.context.cluster;
        let both = async { tokio::try_join!(self.context.workers(), cluster.machines()) };
        let (workers, mut machines) = tokio::time::timeout(LOOK_LIMIT, both)
            .await
            .map_err(|_| "no answer in time".to_owned())?
            .map_err(|failure| failure.to_string())?;

        self.watch(&workers);
        self.tidy_up(&machines);
        recover::without_left_behind(&mut machines, self.latest.values().chain(&self.behind));

        let dead = self.detector.look(Instant::now(), &workers);
        self.forgive(&workers, &machines);
        let protected = self.protected(&machines);
        for (worker, suspected) in dead {
            for machine in protected.iter().filter(|machine| machine.worker.as_deref() == Some(&worker)) {
                let last = self.latest.get(&machine.name);
                // One that only restarted has good points, and nothing was wrong with its recovery.
                if last.is_none_or(|last| !last.is_running() && (!last.blocks() || last.restarted)) {
                    self.begin(new_recovery(&self.context, machine, suspected, last)).await;
                }
            }
        }
        self.requests(&machines).await;
        self.room(&workers, &protected);
        let labelled: Vec<_> = machines.iter().filter(|machine| machine.is_protected()).collect();
        self.snapshot(&workers, &protected, &labelled).await;
        Ok(())
    }

    /// Keeps an eye on every worker's server.
    fn watch(&mut self, workers: &[Worker]) {
        self.eyes.retain(|name, (address, task)| {
            let same = workers.iter().any(|one| one.name == *name && one.address.as_ref() == Some(address));
            if !same {
                task.abort();
            }
            same
        });
        for worker in workers {
            let Some(address) = worker.address.clone().filter(|_| !self.eyes.contains_key(&worker.name)) else {
                continue;
            };
            let task = tokio::spawn(watch::follow(self.context.clone(), worker.name.clone(), address.clone()));
            self.eyes.insert(worker.name.clone(), (address, task));
        }
    }

    /// Removes the records of old copies, once virtax lets them go.
    fn tidy_up(&mut self, machines: &[Machine]) {
        let ended = self.latest.values_mut().filter(|last| !last.is_running());
        for last in ended.chain(&mut self.behind).filter(|last| last.left_behind) {
            let id = &last.old.id;
            if machines.iter().any(|machine| machine.id == *id) {
                self.tidying.entry(id.clone()).or_insert_with(|| {
                    let (context, id) = (self.context.clone(), id.clone());
                    tokio::spawn(async move { drop(recover::remove(&context.cluster, &id).await) })
                });
                continue;
            }
            self.tidying.remove(id);
            last.left_behind = false;
            if let Err(error) = self.context.journal.save(last) {
                tracing::error!("ALERT: {error:#}");
            }
        }
        self.behind.retain(|one| one.left_behind);
    }

    /// Notes the machines that started again without their memory. Until a person decides, they get no new snapshots,
    /// which would push out the good ones.
    async fn restarted(&mut self) {
        let ended: Vec<_> =
            self.snapshots.iter().filter(|(_, (.., task))| task.is_finished()).map(|(name, _)| name.clone()).collect();
        for name in ended {
            let Some((.., task)) = self.snapshots.remove(&name) else { continue };
            // One that crashed starts again.
            let Ok(Restarted { machine, point }) = task.await else { continue };
            let mut recovery = new_recovery(&self.context, &machine, Timestamp::now(), self.latest.get(&name));
            let worker = machine.worker.as_deref().unwrap_or("its worker");
            let why = format!(
                "{name} started again on {worker} without its memory. Its last good snapshot, {point}, is kept, and no \
                 new ones are taken"
            );
            recovery.result = Outcome::Failed;
            recovery.restarted = true;
            recovery.point = Some(point);
            tracing::error!(recovery = recovery.id, machine = name, "ALERT: {why}. Next: {}", recovery.advice());
            recovery.reason = Some(why);
            self.begin(recovery).await;
        }
    }

    /// The machines to protect: labelled, with a name that no other of them has.
    fn protected(&mut self, machines: &[Machine]) -> Vec<Machine> {
        let labelled: Vec<_> = machines.iter().filter(|machine| machine.is_protected()).collect();
        let mut protected = Vec::new();
        for machine in &labelled {
            let same = labelled.iter().filter(|other| other.name == machine.name).count();
            let recovering = self.latest.get(&machine.name).is_some_and(Recovery::is_running);
            if !machine.name.is_empty() && same == 1 {
                protected.push((*machine).clone());
            } else if !recovering && self.warned.insert(machine.id.clone()) {
                tracing::error!(
                    id = machine.id,
                    name = machine.name,
                    "ALERT: not protected. A protected machine needs a name that no other protected machine has"
                );
            }
        }
        protected
    }

    /// Warns once when a machine could not come back if its worker died, and says when it could again.
    fn room(&mut self, workers: &[Worker], protected: &[Machine]) {
        let settled = |machine: &&Machine| !self.latest.get(&machine.name).is_some_and(Recovery::is_running);
        let machines: Vec<_> = protected.iter().filter(settled).collect();
        let lacking = room::lacking(workers, &machines);
        let changed = self.no_room.look(Instant::now(), &lacking);
        for machine in machines.iter().filter(|machine| changed.contains(&machine.id)) {
            let Some(problem) = lacking.get(machine.id.as_str()) else {
                // Once its own worker looks dead, nothing is known about room any more.
                if workers.iter().any(|worker| worker.alive && Some(&worker.name) == machine.worker.as_ref()) {
                    tracing::info!(machine = machine.name, "another worker has room for it again");
                }
                continue;
            };
            tracing::warn!(
                machine = machine.name,
                "{} would not come back if {} died: {}. Next: {}",
                machine.name,
                machine.worker.as_deref().unwrap_or("its worker"),
                problem.reason,
                problem.advice
            );
        }
    }

    /// After a recovery that failed, new snapshots would push out the points that a person may still want. They may go
    /// on when there was nothing to restore from yet and the machine runs again, or when a person took the label off.
    fn forgive(&mut self, workers: &[Worker], machines: &[Machine]) {
        for last in self.latest.values_mut().filter(|last| last.blocks()) {
            let runs_again = machines.iter().any(|machine| {
                let alive = workers.iter().any(|one| one.alive && Some(&one.name) == machine.worker.as_ref());
                machine.id == last.old.id && machine.phase == Phase::Running && alive
            });
            let mut named = machines.iter().filter(|machine| machine.name == last.machine).peekable();
            let let_go = named.peek().is_some() && named.all(|machine| !machine.is_protected());
            if (last.point.is_none() && runs_again) || let_go {
                tracing::info!(machine = last.machine, "the recovery that failed no longer stands in the way");
                last.may_retry = true;
                let forgotten = if last.restarted { self.context.journal.forget_boot(&last.machine) } else { Ok(()) };
                if let Err(error) = forgotten.and_then(|()| self.context.journal.save(last)) {
                    tracing::error!("ALERT: {error:#}");
                }
            }
        }
    }

    async fn begin(&mut self, recovery: Recovery) {
        if recovery.refused {
            tracing::warn!(
                machine = recovery.machine,
                "not restored: {}",
                recovery.reason.as_deref().unwrap_or_default()
            );
            if let Err(error) = self.context.journal.save(&recovery) {
                tracing::error!("ALERT: {error:#}");
            }
            return;
        }
        if let Some((.., task)) = self.snapshots.remove(&recovery.machine) {
            task.abort();
            let _ = task.await;
        }
        if let Err(error) = self.context.journal.save(&recovery) {
            tracing::error!(machine = recovery.machine, "ALERT: cannot start the recovery: {error:#}");
            return;
        }
        self.make_latest(recovery.clone());
        if recovery.is_running() {
            self.running.spawn(recover::run(self.context.clone(), recovery));
        }
    }

    async fn requests(&mut self, machines: &[Machine]) {
        let Ok(files) = std::fs::read_dir(Request::dir(&self.context.config.state_dir)) else { return };
        for path in files.filter_map(|file| Some(file.ok()?.path())) {
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let made = std::fs::metadata(&path).and_then(|about| about.modified());
            let read = std::fs::read(&path).map_err(anyhow::Error::from);
            match read.and_then(|text| Ok(serde_json::from_slice::<Request>(&text)?)) {
                Err(error) => tracing::error!("ignoring the request {}: {error}", path.display()),
                Ok(request) if made.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > Request::VALID)) => {
                    tracing::warn!(machine = request.machine, "ignoring a restore that was asked for too long ago");
                }
                Ok(request) => {
                    let last = self.latest.get(&request.machine);
                    if last.is_some_and(Recovery::is_running) {
                        // Answered once the recovery under way has ended.
                        continue;
                    }
                    if last.is_none_or(|last| last.request.as_ref() != Some(&request.id)) {
                        let recovery = requested(&self.context, &request, machines, last);
                        self.begin(recovery).await;
                    }
                }
            }
            if let Err(error) = std::fs::remove_file(&path) {
                tracing::error!("cannot remove {}: {error}", path.display());
            }
        }
    }

    /// Starts and stops snapshot loops until they match the machines there are.
    async fn snapshot(&mut self, workers: &[Worker], protected: &[Machine], labelled: &[&Machine]) {
        // The proxy cannot tell whose snapshot covers a reply, so a second machine's would release too much. One that
        // has the label but cannot be protected counts too: the replies may be its own.
        let names = names(labelled, |name| self.latest.get(name).is_some_and(Recovery::is_running));
        let strict = self.context.proxy.is_some() && names.len() == 1;
        if self.context.proxy.is_some() && names.len() > 1 {
            if self.warned.insert(STRICT.to_owned()) {
                let names = names.join(", ");
                tracing::error!("ALERT: no reply is released. Strict mode covers one machine, not {names}");
            }
        } else {
            self.warned.remove(STRICT);
        }

        let mut wanted = BTreeMap::new();
        for machine in protected {
            let alive = workers.iter().any(|one| one.alive && Some(&one.name) == machine.worker.as_ref());
            let free = self.latest.get(&machine.name).is_none_or(|last| !last.is_running() && !last.blocks());
            if machine.phase == Phase::Running && alive && free {
                wanted.insert(machine.name.clone(), machine);
            }
            // Virtax says so when someone stopped it, or its command ended. It then starts without its memory. A recovery
            // also stops machines, and the one it makes is called stopped until it runs.
            let recovering = self.latest.get(&machine.name).is_some_and(Recovery::is_running);
            if machine.phase == Phase::Stopped
                && !recovering
                && let Err(error) = self.context.journal.forget_boot(&machine.name)
            {
                tracing::error!("ALERT: {error:#}");
            }
        }
        self.snapshots.retain(|name, (id, was_strict, task)| {
            let same = wanted.get(name).is_some_and(|machine| machine.id == *id) && *was_strict == strict;
            let keep = same && !task.is_finished();
            if !keep {
                tracing::info!(machine = name, id, "snapshots stopped");
                task.abort();
            }
            keep
        });
        for (name, machine) in wanted {
            self.snapshots.entry(name).or_insert_with(|| {
                let task = tokio::spawn(snapshots::protect(self.context.clone(), machine.clone(), strict));
                (machine.id.clone(), strict, task)
            });
        }
    }
}

/// The names of these machines. During a recovery, the old record and the new copy are one machine. Otherwise two with one
/// name are two.
pub fn names<'a>(machines: &[&'a Machine], is_recovering: impl Fn(&str) -> bool) -> Vec<&'a str> {
    let mut names: Vec<_> = machines.iter().map(|machine| machine.name.as_str()).collect();
    names.sort_unstable();
    names.dedup_by(|one, other| one == other && is_recovering(one));
    names
}

pub fn new_recovery<C, P>(
    context: &Context<C, P>,
    machine: &Machine,
    suspected: Timestamp,
    last: Option<&Recovery>,
) -> Recovery {
    let mut old = machine.clone();
    let mut ports = Vec::new();
    // If the last recovery made this copy and then failed, names and ports may not have moved to it yet.
    let unfinished =
        |last: &&Recovery| last.result == Outcome::Failed && last.new_machine.as_ref() == Some(&machine.id);
    if let Some(last) = last.filter(unfinished) {
        old.nets.clone_from(&last.old.nets);
        ports.clone_from(&last.ports);
    }
    let known = last.filter(|last| last.newest_copy().0 == machine.id || last.old.id == machine.id);
    let mut ids = match known {
        Some(last) => last.ids.clone(),
        // A restored machine has older points under ids that this Lifeline never heard of.
        None if machine.labels.contains_key(RECOVERY) => None,
        None => Some(Vec::new()),
    };
    if let Some(ids) = ids.as_mut().filter(|ids| !ids.contains(&machine.id)) {
        ids.push(machine.id.clone());
    }
    Recovery {
        id: context.journal.new_id(),
        machine: machine.name.clone(),
        from: machine.worker.clone(),
        to: None,
        point: None,
        result: Outcome::Running,
        reason: None,
        steps: vec![StepAt { step: Step::Suspected, at: suspected }],
        request: None,
        only_point: None,
        old,
        ids,
        ports,
        tried: Vec::new(),
        new_machine: None,
        may_retry: false,
        retired: false,
        left_behind: false,
        snapshot: None,
        heard: None,
        refused: false,
        called_off: false,
        cuts: BTreeMap::new(),
        restarted: false,
        after_failure: false,
    }
}

/// The recovery that answers a request. The machine may be running, stopped, or gone. `last` is the newest recovery of
/// it that was not refused.
pub fn requested<C, P>(
    context: &Context<C, P>,
    request: &Request,
    machines: &[Machine],
    last: Option<&Recovery>,
) -> Recovery {
    let now = Timestamp::now();
    let found = to_replace(&request.machine, machines, last);
    let refusal = found.as_ref().err().cloned();
    let old = found.unwrap_or_else(|_| Machine {
        id: String::new(),
        name: request.machine.clone(),
        labels: BTreeMap::new(),
        tags: Vec::new(),
        worker: None,
        phase: Phase::Stopped,
        nets: Vec::new(),
        memory: 0,
        called_off: None,
    });
    let mut recovery = new_recovery(context, &old, now, last);
    recovery.machine = request.machine.clone();
    recovery.steps = vec![StepAt { step: Step::Fencing, at: now }];
    recovery.request = Some(request.id.clone());
    recovery.only_point = request.point.clone();
    if let Some(reason) = refusal {
        recovery.result = Outcome::Failed;
        recovery.may_retry = true;
        recovery.refused = true;
        recovery.reason = Some(reason);
        return recovery;
    }
    let there = machines.iter().any(|machine| machine.id == old.id);
    if let Some(last) = last {
        // A port may still lead to the copy before this one, and virtax forgets which ports led to one that is gone.
        if last.result == Outcome::Failed || !there {
            recovery.ports.clone_from(&last.ports);
        }
        // A stopped machine has no worker in virtax, but its last copy may run on where virtax cannot reach it.
        let (id, worker) = last.newest_copy();
        if id == old.id && recovery.from.is_none() {
            recovery.from = worker.map(Into::into);
        }
        recovery.after_failure = last.blocks() && last.point.is_some();
        recovery.retired = !there && last.retired && last.new_machine.is_none();
    }
    recovery
}

/// The machine that a restore by hand has to stop and replace, or why it is refused. One that virtax no longer lists
/// is answered as the last recovery knew it.
fn to_replace(name: &str, machines: &[Machine], last: Option<&Recovery>) -> Result<Machine, String> {
    let protected: Vec<_> = machines.iter().filter(|one| one.is_protected() && one.name == name).collect();
    match (protected.as_slice(), last) {
        ([one], _) => return Ok((*one).clone()),
        ([], None) => return Err(format!("no protected machine is called {name}. `resurgo status` lists them")),
        ([], Some(_)) => {}
        (several, _) => return Err(format!("{} protected machines are called {name}", several.len())),
    }
    // Someone may have taken the label off the last copy, or renamed it. It still has to stop before a new one starts.
    let last = last.expect("it was just checked");
    let (id, worker) = last.newest_copy();
    if let Some(copy) = machines.iter().find(|machine| machine.id == id) {
        if copy.name == name {
            return Ok(copy.clone());
        }
        return Err(format!(
            "the last copy of {name}, {id}, is now called {:?}. Name it {name} again first",
            copy.name
        ));
    }
    if let Some(other) = machines.iter().find(|machine| machine.name == name) {
        return Err(format!(
            "{} is called {name} but is not protected, so a restore would make a second one. Remove or rename it, or \
             protect it with the label {PROTECT}=true",
            other.id
        ));
    }
    Ok(Machine { id: id.to_owned(), worker: worker.map(Into::into), ..last.old.clone() })
}
