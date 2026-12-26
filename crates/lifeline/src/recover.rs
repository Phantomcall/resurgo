//! Bringing one machine back, step by step (section 4 of the PRD).
//!
//! Each step is saved before it is done, and doing a step twice is harmless. So a Lifeline that was killed picks the
//! recovery up at its last saved step.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep};

use crate::cluster::*;
use crate::config::Config;
use crate::journal::{Journal, Outcome, Recovery, Step, StepAt};
use crate::power::{Power, PowerState};

/// For calls that virtax answers from its own records.
const CALL: Duration = Duration::from_secs(30);
/// For a machine to start, a record to go, or a service to answer.
const LONG: Duration = Duration::from_secs(60);
/// How long a worker's power may take to be confirmed off.
const FENCE: Duration = Duration::from_secs(30);
/// A worker that is cut off looks alive until virtax's `dead_after` (15 s) has passed. One still alive after this
/// long was there when it was told to stop the machine.
const SURELY_HEARD: Duration = Duration::from_secs(17);
/// How many points to try.
const TRIES: usize = 3;

pub struct Context<C, P> {
    pub cluster: C,
    pub power: P,
    pub journal: Journal,
    pub config: Config,
    /// One power command at a time.
    pub fencing: Mutex<()>,
}

/// Why a recovery stopped.
struct Stop {
    why: String,
    /// See [`Recovery::may_retry`].
    may_retry: bool,
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self { why, may_retry: false }
    }
}

impl From<Failure> for Stop {
    fn from(failure: Failure) -> Self {
        failure.to_string().into()
    }
}

/// Why a machine did not start from a point.
enum NotStarted {
    /// The point may be at fault: try an older one.
    Point(String),
    /// The worker died: the same point may start on another.
    Worker(String),
}

/// The ready points, newest first.
pub fn usable(mut points: Vec<Point>) -> Vec<Point> {
    points.retain(|point| point.state == PointState::Ready);
    points.sort_by_key(|point| std::cmp::Reverse(point.made));
    points
}

/// Carries the recovery on from its last saved step until it is done or has failed.
pub async fn run<C: Cluster, P: Power>(context: Arc<Context<C, P>>, recovery: Recovery) -> Recovery {
    let started = Instant::now();
    let mut run = Run { context: &context, recovery };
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
            tracing::error!(
                recovery = recovery.id,
                machine = recovery.machine,
                step = recovery.step().name(),
                "ALERT: recovery failed: {}",
                stop.why
            );
            recovery.result = Outcome::Failed;
            recovery.reason = Some(stop.why);
            recovery.may_retry = stop.may_retry;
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
                    self.silence_old().await?;
                    self.enter(Step::Choosing)?;
                }
                Step::Choosing => {
                    self.choose().await?;
                    self.enter(Step::Retiring)?;
                }
                Step::Retiring => {
                    self.retire().await?;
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
            return self.power_off(&worker).await;
        }
        // Asked for by a person, so the machine may be running well: find out that it can be restored first.
        self.choose().await.map_err(|stop| Stop { may_retry: true, ..stop })?;
        let old = self.recovery.old.id.clone();
        self.silence(&old, from.as_deref()).await
    }

    /// Powers the worker off, and answers only once that is certain.
    async fn power_off(&self, worker: &str) -> Result<(), Stop> {
        let _one_at_a_time = self.context.fencing.lock().await;
        let end = Instant::now() + FENCE;
        loop {
            let asked = self.context.power.off(worker).await;
            let state = self.context.power.status(worker).await;
            if state == PowerState::Off {
                tracing::info!(worker, "power off confirmed");
                return Ok(());
            }
            let why = asked.err().unwrap_or_else(|| format!("its power status is {state:?}"));
            if Instant::now() >= end {
                return Err(format!("cannot confirm that {worker} is off, so nothing was restored: {why}").into());
            }
            tracing::warn!(worker, why, "not confirmed off yet");
            sleep(Duration::from_millis(500)).await;
        }
    }

    /// Makes sure that this machine does not run: by asking its worker while that is there, by power if not.
    async fn silence(&self, id: &str, worker: Option<&str>) -> Result<(), Stop> {
        let machine = match insist("read the machine", CALL, || self.cluster().machine(id)).await {
            Err(Failure::Gone) => return Ok(()),
            answer => answer?,
        };
        let never_ran = machine.phase == Phase::Stopped && machine.called_off.is_some();
        let Some(worker) = worker.or(machine.worker.as_deref()) else { return Ok(()) };
        if never_ran {
            return Ok(());
        }
        if !self.is_alive(worker).await? {
            return self.power_off(worker).await;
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
        let end = Instant::now() + SURELY_HEARD;
        while stopped.is_ok() && self.is_alive(worker).await? {
            if Instant::now() >= end {
                return Ok(());
            }
            sleep(Duration::from_secs(1)).await;
        }
        if self.is_alive(worker).await? { Ok(stopped?) } else { self.power_off(worker).await }
    }

    async fn is_alive(&self, worker: &str) -> Result<bool, Stop> {
        let workers = insist("read the workers", CALL, || self.cluster().workers()).await?;
        Ok(workers.iter().any(|one| one.name == worker && one.alive))
    }

    /// Picks the newest point that was not tried yet, and a worker with room for it.
    async fn choose(&mut self) -> Result<(), Stop> {
        let recovery = &self.recovery;
        let points = insist("read the points", CALL, || self.cluster().points(&recovery.machine)).await?;
        let wanted = |point: &Point| match &recovery.only_point {
            Some(only) => point.id == *only,
            None => !recovery.tried.contains(&point.id),
        };
        let Some(point) = usable(points).into_iter().find(wanted) else {
            return Err(match &recovery.only_point {
                Some(only) => format!("{} has no ready point {only}", recovery.machine),
                None if recovery.tried.is_empty() => format!("{} has no ready point", recovery.machine),
                None => format!("{} has no other ready point. Tried {}", recovery.machine, recovery.tried.join(", ")),
            }
            .into());
        };

        let workers = insist("read the workers", CALL, || self.cluster().workers()).await?;
        let died = if recovery.request.is_none() { recovery.from.as_deref() } else { None };
        let room = |worker: &Worker| worker.room.unwrap_or(0);
        let best = workers
            .iter()
            .filter(|worker| worker.alive && worker.open && Some(worker.name.as_str()) != died)
            .max_by_key(|worker| room(worker))
            .ok_or_else(|| "no healthy worker takes machines".to_owned())?;
        if room(best) < point.memory {
            let mib = |bytes: u64| bytes >> 20;
            return Err(format!(
                "no healthy worker has room: {} needs {} MiB and {} has {} MiB",
                recovery.machine,
                mib(point.memory),
                best.name,
                mib(room(best))
            )
            .into());
        }
        let to = best.name.clone();

        // Once the old record is gone, virtax may not say which ports led to it.
        let ports = insist("read the ports", CALL, || self.cluster().ports(&recovery.old.id)).await?;
        for port in ports {
            if !self.recovery.ports.iter().any(|known| known.id == port.id) {
                self.recovery.ports.push(port);
            }
        }
        self.recovery.point = Some(point.id);
        self.recovery.to = Some(to);
        Ok(())
    }

    /// Copies of the chosen point's disks, by block name, made if they are not there yet.
    async fn copy_disks(&self) -> Answer<Vec<(String, String)>> {
        let recovery = &self.recovery;
        let mut copies = Vec::new();
        for (block, frozen) in self.chosen_disks().await? {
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

    async fn chosen_disks(&self) -> Answer<Vec<(String, String)>> {
        let recovery = &self.recovery;
        let points = insist("read the points", CALL, || self.cluster().points(&recovery.machine)).await?;
        let chosen = points.into_iter().find(|point| Some(&point.id) == recovery.point.as_ref());
        chosen.map(|point| point.disks).ok_or(Failure::Gone)
    }

    /// Removes the old machine's record, so that it cannot start again when its worker is back.
    async fn retire(&self) -> Result<(), Stop> {
        if let Err(failure) = self.copy_disks().await {
            // The restoring step copies them again, and turns to an older point if it has to.
            tracing::warn!(recovery = self.recovery.id, "cannot copy the point's disks yet: {failure}");
        }
        self.remove(&self.recovery.old.id).await
    }

    /// Removes a machine that is known not to run. Its disks stay.
    async fn remove(&self, id: &str) -> Result<(), Stop> {
        let gone = insist("remove the machine's record", LONG, || async {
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
        machines.retain(|machine| machine.labels.get(RECOVERY) == Some(&self.recovery.id));
        Ok(machines)
    }

    async fn restore(&mut self) -> Result<(), Stop> {
        loop {
            let why = match self.start().await {
                Ok(id) => {
                    // An answer that was lost can leave a second one behind.
                    for extra in insist("read the machines", CALL, || self.made()).await? {
                        if extra.id != id {
                            self.discard(&extra.id).await?;
                        }
                    }
                    self.recovery.new_machine = Some(id);
                    return Ok(());
                }
                Err(why) => why,
            };
            for machine in insist("read the machines", CALL, || self.made()).await? {
                self.discard(&machine.id).await?;
            }
            self.discard_copies().await;
            let point = self.recovery.point.clone().unwrap_or_default();
            match why {
                NotStarted::Worker(why) => tracing::warn!(recovery = self.recovery.id, why, "choosing another worker"),
                NotStarted::Point(why) => {
                    tracing::warn!(recovery = self.recovery.id, point, why, "the point did not start");
                    self.recovery.tried.push(point);
                    if self.recovery.only_point.is_some() || self.recovery.tried.len() >= TRIES {
                        let tried = self.recovery.tried.join(", ");
                        return Err(format!("the machine did not start from {tried}: {why}").into());
                    }
                }
            }
            self.choose().await?;
            self.save()?;
        }
    }

    /// Starts the machine from the chosen point, or finds the one that was started already, and waits until it runs.
    async fn start(&self) -> Result<String, NotStarted> {
        let recovery = &self.recovery;
        let point = |failure: Failure| NotStarted::Point(failure.to_string());
        let already = insist("read the machines", CALL, || self.made()).await.map_err(point)?;
        let id = match already.into_iter().next() {
            Some(machine) => machine.id,
            None => {
                let mut labels = recovery.old.labels.clone();
                labels.insert(RECOVERY.to_owned(), recovery.id.clone());
                let restore = Restore {
                    point: recovery.point.clone().unwrap_or_default(),
                    disks: self.copy_disks().await.map_err(point)?,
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
                made.await.map_err(point)?
            }
        };

        let end = Instant::now() + LONG;
        let mut look_at = Instant::now() + Duration::from_secs(1);
        loop {
            match self.cluster().machine(&id).await {
                Ok(machine) if machine.phase == Phase::Running => return Ok(id),
                Ok(Machine { called_off: Some(why), .. }) => return Err(NotStarted::Point(why)),
                Ok(_) | Err(Failure::Later(_)) => {}
                Err(failure) => return Err(point(failure)),
            }
            if Instant::now() >= look_at {
                look_at += Duration::from_secs(1);
                self.check_new_worker().await.map_err(NotStarted::Worker)?;
            }
            if Instant::now() >= end {
                return Err(NotStarted::Point(format!("it did not run within {} s", LONG.as_secs())));
            }
            sleep(Duration::from_millis(50)).await;
        }
    }

    async fn check_new_worker(&self) -> Result<(), String> {
        let to = self.recovery.to.as_deref().unwrap_or_default();
        match self.is_alive(to).await {
            Ok(false) => Err(format!("{to} died too")),
            _ => Ok(()),
        }
    }

    /// Takes away a machine that this recovery made and does not keep.
    async fn discard(&self, id: &str) -> Result<(), Stop> {
        self.silence(id, self.recovery.to.as_deref()).await?;
        self.remove(id).await
    }

    /// A machine that did not come up may have written to its disks, so the next try needs fresh copies.
    async fn discard_copies(&self) {
        let copies = insist("read the disks", CALL, || self.cluster().copies(&self.recovery.id)).await;
        for (_, copy) in copies.unwrap_or_default() {
            if let Err(failure) = insist("remove a disk", CALL, || self.cluster().remove_disk(&copy)).await {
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

        let end = Instant::now() + LONG;
        for port in recovery.ports.iter().filter(|port| port.tcp) {
            loop {
                let why = match self.cluster().listens(new, port.port).await {
                    Ok(Some(true) | None) => break,
                    Ok(Some(false)) => "nothing listens there".to_owned(),
                    Err(failure) => failure.to_string(),
                };
                self.check_new_worker().await.map_err(|why| Stop { why, may_retry: true })?;
                if Instant::now() >= end {
                    return Err(format!("the machine runs, but port {} does not answer: {why}", port.port).into());
                }
                sleep(Duration::from_millis(250)).await;
            }
        }
        Ok(())
    }
}
