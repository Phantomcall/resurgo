//! Bringing one machine back, step by step (section 4 of the PRD).
//!
//! Each step is saved before it is done, and doing a step twice is harmless. So a Lifeline that was killed picks the
//! recovery up at its last saved step. While virtax cannot be reached, a recovery waits.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use crate::cluster::*;
use crate::config::Config;
use crate::detect::{AWAY, Detector};
use crate::journal::{Journal, Outcome, Recovery, Step, StepAt};
use crate::power::{Power, PowerState};
use crate::proxy::Proxy;
use crate::snapshots::SPARE;

/// For a machine to start or stop, and for a service to answer.
const LONG: Duration = Duration::from_secs(60);
/// How long a worker's power may take to be confirmed off.
const FENCE: Duration = Duration::from_secs(30);
/// A worker that is cut off looks alive until virtax's `dead_after` has passed. One still alive this much later was
/// there when it was told to stop the machine.
const MARGIN: Duration = Duration::from_secs(2);
/// How many points to try.
const TRIES: usize = 3;

pub struct Context<C, P> {
    pub cluster: C,
    pub power: P,
    /// Only there in strict mode.
    pub proxy: Option<Box<dyn Proxy>>,
    pub journal: Journal,
    pub config: Config,
    /// When Lifeline started.
    pub started: Instant,
    pub fencing: Fencing,
}

/// When and why the last try to cut a worker's power failed, for the recoveries that waited meanwhile.
type LastFailure = Option<(Instant, String)>;

/// One power command at a time for each worker.
#[derive(Default)]
pub struct Fencing(std::sync::Mutex<BTreeMap<String, Arc<Mutex<LastFailure>>>>);

impl Fencing {
    fn of(&self, worker: &str) -> Arc<Mutex<LastFailure>> {
        self.0.lock().unwrap().entry(worker.to_owned()).or_default().clone()
    }
}

/// Why a recovery stopped.
struct Stop {
    why: String,
    /// See [`Recovery::may_retry`].
    may_retry: bool,
    /// See [`Recovery::refused`].
    refused: bool,
    /// See [`Recovery::called_off`].
    called_off: bool,
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self { why, may_retry: false, refused: false, called_off: false }
    }
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        failure.to_string().into()
    }
}

/// The ready points, newest first.
pub fn usable(mut points: Vec<Point>) -> Vec<Point> {
    points.retain(|point| point.state == PointState::Ready);
    points.sort_by_key(|point| std::cmp::Reverse(point.made));
    points
}

/// Carries the recovery on from its last saved step until it is done or has failed.
pub async fn run<C: Cluster, P: Power>(context: Arc<Context<C, P>>, recovery: Recovery) -> Recovery {
    go(context, recovery, false).await
}

/// As [`run`], for a recovery that an earlier Lifeline left unfinished, however long ago that was.
pub async fn carry_on<C: Cluster, P: Power>(context: Arc<Context<C, P>>, recovery: Recovery) -> Recovery {
    go(context, recovery, true).await
}

async fn go<C: Cluster, P: Power>(context: Arc<Context<C, P>>, recovery: Recovery, is_old: bool) -> Recovery {
    let started = Instant::now();
    let mut run = Run { context: &context, recovery, is_old };
    let ended = run.steps().await;
    let mut recovery = run.recovery;
    match ended {
        Ok(()) => tracing::info!(
            recovery = recovery.id,
            machine = recovery.machine,
            worker = recovery.to,
            seconds = started.elapsed().as_secs_f64(),
            "recovered"
        ),
        Err(stop) => {
            recovery.result = Outcome::Failed;
            recovery.may_retry = stop.may_retry;
            recovery.refused = stop.refused;
            recovery.called_off = stop.called_off;
            if stop.refused {
                tracing::warn!(recovery = recovery.id, machine = recovery.machine, "not restored: {}", stop.why);
            } else {
                tracing::error!(
                    recovery = recovery.id,
                    machine = recovery.machine,
                    step = recovery.step().name(),
                    "ALERT: recovery failed: {}. Next: {}",
                    stop.why,
                    recovery.advice()
                );
            }
            recovery.reason = Some(stop.why);
            if let Err(error) = context.journal.save(&recovery) {
                tracing::error!("ALERT: {error:#}");
            }
        }
    }
    recovery
}

struct Run<'a, C, P> {
    context: &'a Context<C, P>,
    recovery: Recovery,
    /// It was left by an earlier Lifeline, so its worker may have been repaired since.
    is_old: bool,
}

impl<C: Cluster, P: Power> Run<'_, C, P> {
    fn cluster(&self) -> &C {
        &self.context.cluster
    }

    fn save(&self) -> Result<(), Stop> {
        // Going on without the record could repeat a step that must not be repeated blindly.
        self.context.journal.save(&self.recovery).map_err(|error| format!("{error:#}").into())
    }

    fn enter(&mut self, step: Step) -> Result<(), Stop> {
        tracing::info!(recovery = self.recovery.id, machine = self.recovery.machine, "{}", step.name());
        self.recovery.steps.push(StepAt { step, at: Timestamp::now() });
        self.save()
    }

    async fn steps(&mut self) -> Result<(), Stop> {
        loop {
            match self.recovery.step() {
                Step::Suspected => self.enter(Step::Fencing)?,
                Step::Fencing => {
                    if let Err(stop) = self.silence_old().await {
                        // A person may remove the record next.
                        if let Err(failure) = self.note_ports(LONG).await {
                            tracing::warn!(recovery = self.recovery.id, "the public ports are not known: {failure}");
                        }
                        return Err(stop);
                    }
                    self.enter(Step::Choosing)?;
                }
                Step::Choosing => {
                    self.choose().await?;
                    self.enter(Step::Retiring)?;
                }
                Step::Retiring => {
                    self.retire().await?;
                    self.recovery.retired = true;
                    self.enter(Step::Restoring)?;
                }
                Step::Restoring => {
                    self.restore().await?;
                    self.enter(Step::Rerouting)?;
                }
                Step::Rerouting => {
                    self.reroute().await?;
                    self.recovery.result = Outcome::Done;
                    self.enter(Step::Done)?;
                }
                Step::Done => return Ok(()),
            }
        }
    }

    /// Makes sure that the old copy does not run.
    async fn silence_old(&mut self) -> Result<(), Stop> {
        let from = self.recovery.from.clone();
        if self.recovery.request.is_none() {
            let worker = from.ok_or_else(|| "the recovery does not say which worker died".to_owned())?;
            // With the power off already, there is nothing to cut and no doubt.
            let is_off = self.is_old && self.context.power.status(&worker).await == PowerState::Off;
            if is_off || (!self.is_old || self.is_dead(&worker).await?) && self.power_off(&worker).await? {
                return Ok(());
            }
            let machine = &self.recovery.machine;
            let called_off = !self.may_have_been_cut(&worker);
            let why = if called_off {
                format!(
                    "{worker} is alive again, so its power was not cut and nothing was restored. If it restarted, \
                     {machine} started again without its memory"
                )
            } else {
                format!(
                    "{worker} is alive again, but Lifeline had asked for its power to be cut. Nothing was restored. If \
                     the power was cut, {machine} started again without its memory"
                )
            };
            return Err(Stop { why, may_retry: true, refused: false, called_off });
        }
        // A person asked for it, so the machine may be running well. Find out first that it can be restored. If not,
        // nothing has changed. If the stop fails, protection goes on, unless new points would push out the good ones.
        self.choose().await.map_err(|stop| Stop { may_retry: true, refused: true, ..stop })?;
        let may_retry = !self.recovery.after_failure;
        if self.recovery.retired {
            return Ok(());
        }
        self.silence_known(from.as_deref()).await.map_err(|stop| Stop { may_retry, ..stop })
    }

    /// Whether Lifeline has asked for this worker's power to be cut since it was suspected. Another machine's recovery
    /// may have done so.
    fn may_have_been_cut(&self, worker: &str) -> bool {
        let since = self.recovery.steps.first().map(|first| first.at);
        match self.context.journal.load() {
            Ok(all) => all.iter().any(|one| one.cuts.get(worker).is_some_and(|at| Some(*at) >= since)),
            Err(error) => {
                tracing::warn!("whether the power of {worker} was cut is not known: {error:#}");
                true
            }
        }
    }

    /// Makes sure that the machine a person wants replaced does not run. `last_on` is where it was last known to be.
    async fn silence_known(&mut self, last_on: Option<&str>) -> Result<(), Stop> {
        let id = self.recovery.old.id.clone();
        loop {
            let on = match insist("read the machine", FOREVER, || self.cluster().machine(&id)).await {
                Err(Failure::Gone) => None,
                machine => machine?.worker,
            };
            if let Some(worker) = on {
                return self.halt(&id, &worker).await;
            }
            // Virtax calls it stopped, or has no record of it. That says nothing about a worker it cannot reach.
            if self.runs_nowhere(last_on).await? {
                return Ok(());
            }
        }
    }

    /// Whether no worker can still run a machine that virtax has on none: each is alive and heard that, or is off.
    /// False when one changed meanwhile. Only the worker it was last on may be powered off for this.
    async fn runs_nowhere(&mut self, last_on: Option<&str>) -> Result<bool, Stop> {
        let mut names: Vec<_> = self.workers().await?.into_iter().map(|worker| worker.name).collect();
        names.extend(last_on.filter(|last| names.iter().all(|name| name != last)).map(Into::into));
        let mut alive = Vec::new();
        for name in names {
            if !self.is_dead(&name).await? {
                alive.push(name);
            } else if Some(name.as_str()) == last_on {
                if !self.power_off(&name).await? {
                    return Ok(false);
                }
            } else if self.context.power.status(&name).await != PowerState::Off {
                let machine = &self.recovery.machine;
                return Err(format!(
                    "{machine} may still run on {name}, which virtax cannot reach and which is not confirmed off. Power \
                     {name} off or bring it back, then ask again"
                )
                .into());
            }
        }
        self.stay_alive(&alive).await
    }

    /// Powers a dead worker off, and answers only once that is certain. False when it is alive again: then its power
    /// stays on, unless it was cut already.
    async fn power_off(&mut self, worker: &str) -> Result<bool, Stop> {
        let asked_at = Instant::now();
        let turn = self.context.fencing.of(worker);
        let mut last_failure = turn.lock().await;
        let end = Instant::now() + FENCE;
        let mut cut = false;
        let mut noted = false;
        loop {
            if !cut && self.is_alive(worker).await? {
                return Ok(false);
            }
            // Another machine's recovery tried for long enough while this one waited.
            if let Some((at, why)) = &*last_failure
                && *at > asked_at
            {
                return Err(why.clone().into());
            }
            if !noted {
                self.recovery.cuts.insert(worker.to_owned(), Timestamp::now());
                self.save()?;
                noted = true;
            }
            let asked = self.context.power.off(worker).await;
            let state = self.context.power.status(worker).await;
            if state == PowerState::Off {
                tracing::info!(worker, "power off confirmed");
                return Ok(true);
            }
            cut |= asked.is_ok();
            let why = asked.err().unwrap_or_else(|| format!("its power status is {state:?}"));
            if Instant::now() >= end {
                let why = format!("cannot confirm that {worker} is off, so nothing was restored: {why}");
                *last_failure = Some((Instant::now(), why.clone()));
                return Err(why.into());
            }
            tracing::warn!(worker, why, "not confirmed off yet");
            sleep(Duration::from_millis(500)).await;
        }
    }

    /// Makes sure that this machine does not run: by asking its worker while that is there, by power if not.
    async fn halt(&mut self, id: &str, worker: &str) -> Result<(), Stop> {
        loop {
            if self.is_dead(worker).await? {
                if self.power_off(worker).await? {
                    return Ok(());
                }
                continue;
            }
            let stopped = insist("stop the machine", LONG, || async {
                match self.cluster().machine(id).await {
                    Err(Failure::Gone) => return Ok(()),
                    Ok(now) if now.phase == Phase::Stopped => return Ok(()),
                    other => other?,
                };
                self.cluster().force_stop(id).await?;
                Err(Failure::Later("it has not stopped yet".into()))
            });
            let stopped = stopped.await;
            // Virtax also calls a machine stopped when it could not reach the worker.
            if self.stay_alive(&[worker.to_owned()]).await? {
                return Ok(stopped?);
            }
        }
    }

    async fn workers(&self) -> Result<Vec<Worker>, Stop> {
        Ok(insist("read the workers", FOREVER, || self.cluster().workers()).await?)
    }

    async fn is_alive(&self, worker: &str) -> Result<bool, Stop> {
        Ok(self.workers().await?.iter().any(|one| one.name == worker && one.alive))
    }

    /// Whether the worker is surely dead, by the same rules as for the first one. While every worker looks dead the
    /// fault may be ours, so this waits.
    async fn is_dead(&self, worker: &str) -> Result<bool, Stop> {
        let mut detector = Detector::new(self.context.started, self.context.config.confirm_after);
        loop {
            let workers = self.workers().await?;
            let dead = detector.look(Instant::now(), &workers);
            match workers.iter().find(|one| one.name == worker) {
                Some(one) if one.alive => return Ok(false),
                Some(_) if dead.iter().any(|(name, _)| name == worker) => return Ok(true),
                Some(_) => sleep(Duration::from_millis(500)).await,
                // It left the cluster. Only its power can tell.
                None => return Ok(true),
            }
        }
    }

    /// Whether these workers stay alive for long enough to rule out that one was cut off already.
    async fn stay_alive(&self, names: &[String]) -> Result<bool, Stop> {
        let mut since = Instant::now();
        loop {
            let asked = Instant::now();
            let workers = self.workers().await?;
            if !names.iter().all(|name| workers.iter().any(|one| one.name == *name && one.alive)) {
                return Ok(false);
            }
            if asked.elapsed() > AWAY {
                since = Instant::now();
            }
            if since.elapsed() >= self.context.config.dead_after + MARGIN {
                return Ok(true);
            }
            sleep(Duration::from_secs(1)).await;
        }
    }

    /// Picks the newest point that was not tried yet, and a worker with room for it.
    async fn choose(&mut self) -> Result<(), Stop> {
        let recovery = &self.recovery;
        let mut points = usable(insist("read the points", FOREVER, || self.cluster().points(&recovery.machine)).await?);
        // Lifeline may not have got to check whether the machine had restarted before its newest point. Those come last.
        if let Some(good) = self.context.journal.boot(&recovery.machine) {
            points.sort_by_key(|point| !good.knows(&point.id));
        }
        // A deleted machine may have had the same name. Its memory is used only when a person names the point.
        let own = |point: &Point| recovery.ids.as_ref().is_none_or(|ids| ids.contains(&point.of));
        let foreign = points.iter().filter(|point| !own(point)).count();
        let wanted = |point: &Point| match &recovery.only_point {
            Some(only) => point.id == *only,
            None => own(point) && !recovery.tried.contains(&point.id),
        };
        let Some(point) = points.into_iter().find(wanted) else {
            return Err(match &recovery.only_point {
                Some(only) => format!("{} has no ready point {only}", recovery.machine),
                None if recovery.tried.is_empty() && foreign > 0 => format!(
                    "{} has no ready point of its own. {foreign} are of a deleted machine with that name. To use one \
                     anyway, run `resurgo restore {0} --point pnt_...`",
                    recovery.machine
                ),
                None if recovery.tried.is_empty() => format!("{} has no ready point", recovery.machine),
                None => format!("{} has no other ready point. Tried {}", recovery.machine, recovery.tried.join(", ")),
            }
            .into());
        };
        // In strict mode, everyone who got a reply has to find their write again.
        let released = self.context.proxy.as_ref().and_then(|_| self.context.journal.released(&recovery.machine));
        if let Some(released) = released.filter(|released| point.made < released.made) {
            let (older, newer) = (point.id, released.point);
            return Err(format!(
                "{older} is older than {newer}, whose replies went out, so it lacks confirmed writes. To restore it \
                 anyway, set strict = false"
            )
            .into());
        }

        self.note_ports(FOREVER).await?;
        self.recovery.point = Some(point.id);
        self.recovery.to = Some(self.choose_worker(point.memory).await?);
        Ok(())
    }

    /// Once the old record is gone, virtax may not say which ports led to it.
    async fn note_ports(&mut self, limit: Duration) -> Answer<()> {
        let ports = insist("read the ports", limit, || self.cluster().ports(&self.recovery.old.id)).await?;
        for port in ports {
            if !self.recovery.ports.iter().any(|known| known.id == port.id) {
                self.recovery.ports.push(port);
            }
        }
        Ok(())
    }

    async fn choose_worker(&self, memory: u64) -> Result<String, Stop> {
        let mut workers = self.workers().await?;
        workers.retain(|worker| worker.alive && worker.open);
        let room = |worker: &Worker| worker.room.unwrap_or(0);
        // One that was just powered off can look alive for a while, so the old worker comes last.
        let best = workers
            .iter()
            .filter(|worker| room(worker) >= memory)
            .max_by_key(|worker| (Some(&worker.name) != self.recovery.from.as_ref(), room(worker)));
        if let Some(best) = best {
            return Ok(best.name.clone());
        }
        let mib = |bytes: u64| bytes >> 20;
        Err(match workers.iter().max_by_key(|worker| room(worker)) {
            None => "no healthy worker takes machines".to_owned(),
            Some(most) => format!(
                "no healthy worker has room: {} needs {} MiB, and the most is {} MiB on {}",
                self.recovery.machine,
                mib(memory),
                mib(room(most)),
                most.name
            ),
        }
        .into())
    }

    /// Copies of the chosen point's disks, by block name, made if they are not there yet.
    async fn copy_disks(&self) -> Answer<Vec<(String, String)>> {
        let recovery = &self.recovery;
        let points = insist("read the points", FOREVER, || self.cluster().points(&recovery.machine)).await?;
        let chosen = points.into_iter().find(|point| Some(&point.id) == recovery.point.as_ref());
        let mut copies = Vec::new();
        for (block, frozen) in chosen.ok_or(Failure::Gone)?.disks {
            let copy = insist("copy a disk", LONG, || async {
                let made: BTreeMap<_, _> = self.cluster().copies(&recovery.id).await?.into_iter().collect();
                match made.get(&frozen) {
                    Some(copy) => Ok(copy.clone()),
                    None => self.cluster().copy_disk(&frozen, &recovery.id).await,
                }
            });
            copies.push((block, copy.await?));
        }
        for (_, copy) in &copies {
            insist("wait for a disk", LONG, || self.cluster().disk_ready(copy)).await?;
        }
        Ok(copies)
    }

    /// Removes the old machine's record, so that it cannot start again when its worker is back.
    async fn retire(&self) -> Result<(), Stop> {
        if let Err(failure) = self.copy_disks().await {
            // The restoring step copies them again, and turns to an older point if it has to.
            tracing::warn!(recovery = self.recovery.id, "cannot copy the point's disks yet: {failure}");
        }
        self.remove(&self.recovery.old.id).await
    }

    /// Removes a machine that is known not to run, however long that takes. Its disks stay.
    async fn remove(&self, id: &str) -> Result<(), Stop> {
        let gone = insist("remove the machine's record", FOREVER, || async {
            match self.cluster().force_stop(id).await {
                Err(Failure::Gone) => return Ok(()),
                // A stopped machine may refuse to be stopped. Whether it can be removed is what counts.
                Err(why) => tracing::debug!(id, "not stopped: {why}"),
                Ok(()) => {}
            }
            self.cluster().remove_machine(id).await
        });
        Ok(gone.await?)
    }

    /// The machines this recovery made.
    async fn made(&self) -> Answer<Vec<Machine>> {
        let mut machines = self.cluster().machines().await?;
        let Recovery { id, old, .. } = &self.recovery;
        machines.retain(|machine| machine.labels.get(RECOVERY) == Some(id) && machine.name == old.name);
        Ok(machines)
    }

    async fn restore(&mut self) -> Result<(), Stop> {
        loop {
            let why = match self.start().await {
                Ok(id) => {
                    self.recovery.new_machine = Some(id.clone());
                    self.expect_boot(&id).await?;
                    // An answer that was lost can leave a second one behind.
                    for extra in insist("read the machines", FOREVER, || self.made()).await? {
                        if extra.id != id {
                            self.discard(&extra).await?;
                        }
                    }
                    return Ok(());
                }
                Err(failure) => failure.to_string(),
            };
            let to = self.recovery.to.clone().unwrap_or_default();
            let died = !self.is_alive(&to).await?;
            if died && !self.is_dead(&to).await? {
                continue; // It is back, so look at the copy there again.
            }
            for machine in insist("read the machines", FOREVER, || self.made()).await? {
                if let Err(stop) = self.discard(&machine).await {
                    // It may run, so a restore by hand has to know of it.
                    self.recovery.new_machine = Some(machine.id);
                    return Err(stop);
                }
            }
            self.discard_copies().await;
            if died {
                // The point is not to blame.
                tracing::warn!(recovery = self.recovery.id, worker = to, why, "it died too: choosing another worker");
            } else {
                let point = self.recovery.point.clone().unwrap_or_default();
                tracing::warn!(recovery = self.recovery.id, point, why, "the machine did not start from this point");
                self.recovery.tried.push(point);
                if self.recovery.only_point.is_some() || self.recovery.tried.len() >= TRIES {
                    let tried = self.recovery.tried.join(", ");
                    return Err(format!("the machine did not start from {tried}: {why}").into());
                }
            }
            self.choose().await?;
            self.save()?;
        }
    }

    /// Notes which boot the restored machine is in, before its first snapshot. If its worker restarts until then, that
    /// snapshot shows it.
    async fn expect_boot(&self, id: &str) -> Result<(), Stop> {
        let Recovery { machine, point, .. } = &self.recovery;
        let Some((known, chosen)) = self.context.journal.boot(machine).zip(point.as_ref()) else { return Ok(()) };
        let Some(boot) = known.of(chosen) else { return Ok(()) };
        let points = insist("read the points", FOREVER, || self.cluster().points(machine)).await?;
        let Some(made) = points.iter().find(|one| one.id == *chosen).map(|one| one.made) else { return Ok(()) };
        let keep = self.context.config.keep_ready + SPARE;
        let saved = self.context.journal.save_boot(machine, id, boot, (chosen, made), keep);
        saved.map_err(|error| format!("{error:#}").into())
    }

    /// Starts the machine from the chosen point, or finds the one that was started already, and waits until it runs.
    async fn start(&self) -> Answer<String> {
        let recovery = &self.recovery;
        let already = insist("read the machines", FOREVER, || self.made()).await?;
        let id = match already.into_iter().next() {
            Some(machine) => machine.id,
            None => {
                insist("read the workers", FOREVER, || self.check_new_worker()).await?;
                let mut labels = recovery.old.labels.clone();
                labels.insert(RECOVERY.to_owned(), recovery.id.clone());
                let restore = Restore {
                    point: recovery.point.clone().unwrap_or_default(),
                    disks: self.copy_disks().await?,
                    name: recovery.old.name.clone(),
                    labels,
                    tags: recovery.old.tags.clone(),
                    worker: recovery.to.clone().unwrap_or_default(),
                };
                let made = insist("start the machine", LONG, || async {
                    match self.made().await?.into_iter().next() {
                        Some(machine) => Ok(machine.id),
                        None => self.cluster().restore(restore.clone()).await,
                    }
                });
                made.await?
            }
        };
        let runs = insist("see the machine run", LONG, || async {
            let machine = self.cluster().machine(&id).await?;
            match machine.called_off {
                _ if machine.phase == Phase::Running => Ok(()),
                Some(why) => Err(Failure::Refused(why)),
                None => {
                    self.check_new_worker().await?;
                    Err(Failure::Later("it does not run yet".into()))
                }
            }
        });
        runs.await?;
        Ok(id)
    }

    /// Refuses when the worker that gets the machine looks dead.
    async fn check_new_worker(&self) -> Answer<()> {
        let to = self.recovery.to.as_deref().unwrap_or_default();
        let alive = self.cluster().workers().await?.iter().any(|one| one.name == to && one.alive);
        if alive { Ok(()) } else { Err(Failure::Refused(format!("{to} died too"))) }
    }

    /// Takes away a machine that this recovery made and does not keep.
    async fn discard(&mut self, machine: &Machine) -> Result<(), Stop> {
        let never_ran = machine.phase == Phase::Stopped && machine.called_off.is_some();
        if !never_ran {
            self.halt(&machine.id, &self.recovery.to.clone().unwrap_or_default()).await?;
        }
        self.remove(&machine.id).await
    }

    /// A machine that did not come up may have written to its disks, so the next try needs fresh copies.
    async fn discard_copies(&self) {
        let copies = insist("read the disks", FOREVER, || self.cluster().copies(&self.recovery.id)).await;
        for (_, copy) in copies.unwrap_or_default() {
            if let Err(failure) = insist("remove a disk", LONG, || self.cluster().remove_disk(&copy)).await {
                tracing::warn!(disk = copy, "left behind: {failure}");
            }
        }
    }

    /// Moves names and ports to the new copy, and waits until its service answers.
    async fn reroute(&self) -> Result<(), Stop> {
        let recovery = &self.recovery;
        let new = recovery.new_machine.as_deref().ok_or_else(|| "the new machine is not known".to_owned())?;
        for net in recovery.old.nets.iter().filter(|net| !net.names.is_empty()) {
            insist("move an internal name", LONG, || self.cluster().set_names(new, net)).await?;
        }
        for port in &recovery.ports {
            match insist("move a public port", LONG, || self.cluster().route(port, new)).await {
                Err(Failure::Gone) => tracing::warn!(port = port.id, "the public port is not there any more"),
                answer => answer?,
            }
        }
        for port in recovery.ports.iter().filter(|port| port.tcp) {
            let answers = insist("get an answer from the service", LONG, || async {
                let why = match self.cluster().listens(new, port.port).await {
                    Ok(Some(true) | None) => return Ok(()),
                    Ok(Some(false)) => Failure::Later("nothing listens there".into()),
                    Err(failure) => failure,
                };
                self.check_new_worker().await?;
                Err(why)
            });
            if let Err(failure) = answers.await {
                // All has moved, so if the new worker died, this is an ordinary failure of a protected machine.
                let may_retry = !self.is_alive(recovery.to.as_deref().unwrap_or_default()).await?;
                let why = format!("the machine runs, but port {} does not answer: {failure}", port.port);
                return Err(Stop { why, may_retry, refused: false, called_off: false });
            }
        }
        Ok(())
    }
}
