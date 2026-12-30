//! The live source: what Lifeline and virtax say now. Machines and recoveries come from Lifeline's own
//! [`Status::read`], the same as `resurgo status` shows, so the control room and the terminal never disagree.
//!
//! Two answers are too slow to ask for at every read, five times a second, so each has its own task that asks once a
//! second, and a read takes its last answer:
//!
//! - **The power** of each worker, from the `status` command in `resurgo.toml`. It starts `sudo` and `pgrep`.
//! - **Resurgo's own check** of each worker: a TCP connection to its address. A server that is gone doesn't answer it,
//!   while virtax needs 7 to 15 seconds to notice. A server whose virtax program hangs still answers.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use resurgo_lifeline::cluster::{Cluster, Machine as VMachine};
use resurgo_lifeline::config::Config;
use resurgo_lifeline::journal::{self, Recovery as VRecovery};
use resurgo_lifeline::power::{Power as PowerCommands, PowerState};
use resurgo_lifeline::recover::without_left_behind;
use resurgo_lifeline::status::{MachineStatus, State, Status as LifelineStatus};
use tokio::task::JoinHandle;

use crate::Source;
use crate::model::{
    Health, Heard, Machine, MachineState, Outcome, Power, Recovery, Snapshot, Status, Step, StepAt, Worker,
};

/// How often the power and each worker are checked.
pub const CHECK_EVERY: Duration = Duration::from_secs(1);
/// How long one check of a worker may take. Less than [`CHECK_EVERY`], so that checks never pile up.
const CHECK_LIMIT: Duration = Duration::from_millis(800);
/// How long virtax may take for one read. Less than [`crate::READ_LIMIT`], so that the reason shown names virtax.
const VIRTAX_LIMIT: Duration = Duration::from_millis(900);

/// A worker as virtax lists it, with the address that Lifeline's own `Worker` doesn't have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub name: String,
    pub alive: bool,
    /// Such as `10.77.0.20`, or with a port.
    pub at: String,
}

/// Lists the workers. On virtax, that is [`virtax::Client`].
pub trait Members: Send + Sync + 'static {
    fn members(&self) -> impl Future<Output = Result<Vec<Member>, String>> + Send;
}

impl Members for virtax::Client {
    async fn members(&self) -> Result<Vec<Member>, String> {
        let nodes = self.nodes().await.map_err(|error| format!("cannot list the workers: {error}"))?;
        let workers = nodes.members.into_iter().filter_map(|member| match member {
            virtax::Member::Worker(worker) => Some(Member {
                name: worker.name.to_string(),
                alive: worker.health == virtax::Health::Alive,
                at: worker.at,
            }),
            _ => None,
        });
        Ok(workers.collect())
    }
}

/// What the two checking tasks found, shared with the reads.
#[derive(Debug, Default)]
struct Found {
    power: BTreeMap<String, PowerState>,
    heard: BTreeMap<String, Timestamp>,
    /// Where to check each worker. The reads keep it up to date.
    addresses: BTreeMap<String, String>,
}

pub struct Live<C, M> {
    cluster: C,
    members: M,
    config: Config,
    found: Arc<Mutex<Found>>,
    tasks: Vec<JoinHandle<()>>,
}

impl<C, M> Drop for Live<C, M> {
    fn drop(&mut self) {
        self.tasks.iter().for_each(JoinHandle::abort);
    }
}

fn lock(found: &Mutex<Found>) -> MutexGuard<'_, Found> {
    found.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl<C: Cluster, M: Members> Live<C, M> {
    /// Starts the two checking tasks. `check_port` is used for a worker whose address has none: 22, its SSH server.
    pub fn start(cluster: C, members: M, power: impl PowerCommands, config: Config, check_port: u16) -> Self {
        let found = Arc::new(Mutex::new(Found::default()));
        let workers: Vec<String> = config.power.keys().cloned().collect();
        let power = tokio::spawn(check_power(power, workers, found.clone()));
        let heard = tokio::spawn(check_workers(check_port, found.clone()));
        Self { cluster, members, config, found, tasks: vec![power, heard] }
    }
}

async fn check_power(power: impl PowerCommands, workers: Vec<String>, found: Arc<Mutex<Found>>) {
    let (power, found) = (&power, &found);
    // Each worker at its own pace: one command can take up to 10 s, and the others shouldn't wait for it.
    let checks = workers.into_iter().map(|worker| async move {
        let mut every = tokio::time::interval(CHECK_EVERY);
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            every.tick().await;
            let state = power.status(&worker).await;
            lock(found).power.insert(worker.clone(), state);
        }
    });
    futures_util::future::join_all(checks).await;
}

async fn check_workers(port: u16, found: Arc<Mutex<Found>>) {
    let mut every = tokio::time::interval(CHECK_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let addresses = lock(&found).addresses.clone();
        let found = &found;
        let checks = addresses.into_iter().map(|(worker, at)| async move {
            let address = if at.contains(':') { at } else { format!("{at}:{port}") };
            let connect = tokio::net::TcpStream::connect(address);
            // Saved at once, so that a server that is gone holds up no other.
            if matches!(tokio::time::timeout(CHECK_LIMIT, connect).await, Ok(Ok(_))) {
                lock(found).heard.insert(worker, Timestamp::now());
            }
        });
        futures_util::future::join_all(checks).await;
    }
}

impl<C: Cluster, M: Members> Source for Live<C, M> {
    async fn read(&mut self, _: Timestamp) -> Result<Snapshot, String> {
        // All at once: one after the other, they would pass the 1 s of a read as soon as virtax takes 200 ms for each.
        let answers = async {
            tokio::try_join!(
                async { LifelineStatus::read(&self.cluster, &self.config).await.map_err(|error| format!("{error:#}")) },
                async { self.cluster.machines().await.map_err(|why| format!("cannot list the machines: {why}")) },
                self.members.members(),
            )
        };
        let (status, mut all, members) = tokio::time::timeout(VIRTAX_LIMIT, answers)
            .await
            .map_err(|_| "virtax gives no answer in time. Check that its control server runs".to_owned())??;
        without_left_behind(&mut all, &status.recoveries);
        let found = {
            let mut found = lock(&self.found);
            found.addresses = members.iter().map(|member| (member.name.clone(), member.at.clone())).collect();
            (found.power.clone(), found.heard.clone())
        };
        Ok(snapshot(&status, &all, &members, &self.config, found))
    }
}

/// Puts what Lifeline, virtax and the two checks say into the API's shapes.
fn snapshot(
    status: &LifelineStatus,
    all: &[VMachine],
    members: &[Member],
    config: &Config,
    (power, heard): (BTreeMap<String, PowerState>, BTreeMap<String, Timestamp>),
) -> Snapshot {
    // Lifeline holds replies in strict mode only while exactly one machine has the label, whether or not it can be
    // protected: the proxy can't tell whose snapshot covers a reply.
    let labelled: Vec<&VMachine> = all.iter().filter(|machine| machine.is_protected()).collect();
    let strict = match labelled.as_slice() {
        [only] if config.strict => Some(only.name.as_str()),
        _ => None,
    };
    let mut machines: Vec<Machine> = status.machines.iter().map(|machine| protected(machine, strict)).collect();
    // The others are on the screen too, as not protected.
    let mut named: BTreeSet<String> = machines.iter().map(|machine| machine.name.clone()).collect();
    for machine in all {
        if named.insert(machine.name.clone()) {
            machines.push(Machine {
                name: machine.name.clone(),
                worker: machine.worker.clone(),
                state: MachineState::Unprotected,
                last_ready_point: None,
                last_ready_at: None,
                strict: false,
                warning: None,
            });
        }
    }
    machines.sort_by(|one, other| one.name.cmp(&other.name));

    let workers = members
        .iter()
        .map(|member| Worker {
            name: member.name.clone(),
            health: if member.alive { Health::Alive } else { Health::Dead },
            power: match power.get(&member.name) {
                Some(PowerState::On) => Power::On,
                Some(PowerState::Off) => Power::Off,
                Some(PowerState::Unknown) | None => Power::Unknown,
            },
            last_heard_at: heard.get(&member.name).copied(),
        })
        .collect();

    // Lifeline keeps them oldest first. The API answers newest first.
    let recoveries = status.recoveries.iter().rev().map(recovery).collect();
    Snapshot { status: Status { machines, workers }, recoveries }
}

fn protected(machine: &MachineStatus, strict: Option<&str>) -> Machine {
    let newest = machine.newest.as_ref();
    Machine {
        name: machine.name.clone(),
        worker: machine.worker.clone(),
        state: match machine.state {
            State::Protected => MachineState::Protected,
            State::Unprotected => MachineState::Unprotected,
            State::Recovering => MachineState::Recovering,
            State::Failed => MachineState::Failed,
        },
        last_ready_point: newest.map(|point| point.id.clone()),
        last_ready_at: newest.and_then(|point| time(point.made)),
        strict: strict == Some(machine.name.as_str()),
        warning: warning(machine),
    }
}

/// In the words of `resurgo status`: what is wrong, then what to do. A protected machine can have both problems.
fn warning(machine: &MachineStatus) -> Option<String> {
    let MachineStatus { name, worker, problem, no_room, .. } = machine;
    let worker = worker.as_deref().unwrap_or("its worker");
    let problem = problem.as_ref().map(|one| format!("{}. Next: {}.", one.reason, one.advice));
    let no_room = no_room
        .as_ref()
        .map(|one| format!("{name} would not come back if {worker} died: {}. Next: {}.", one.reason, one.advice));
    let both: Vec<_> = [problem, no_room].into_iter().flatten().collect();
    (!both.is_empty()).then(|| both.join(" "))
}

fn time(at: SystemTime) -> Option<Timestamp> {
    Timestamp::try_from(at).ok().filter(|at| at.as_second() > 0)
}

fn recovery(from: &VRecovery) -> Recovery {
    Recovery {
        id: from.id.clone(),
        machine: from.machine.clone(),
        from: from.from.clone(),
        to: from.to.clone(),
        point: from.point.clone(),
        result: match from.result {
            journal::Outcome::Running => Outcome::Running,
            journal::Outcome::Done => Outcome::Done,
            journal::Outcome::Failed => Outcome::Failed,
        },
        reason: from.reason.clone(),
        may_retry: from.may_retry,
        refused: from.refused,
        called_off: from.called_off,
        restarted: from.restarted,
        heard: from.heard.map(|heard| Heard { writes: heard.writes, differed: heard.differed }),
        steps: from.steps.iter().map(|step| StepAt { step: self::step(step.step), at: step.at }).collect(),
    }
}

fn step(from: journal::Step) -> Step {
    match from {
        journal::Step::Suspected => Step::Suspected,
        journal::Step::Fencing => Step::Fencing,
        journal::Step::Choosing => Step::Choosing,
        journal::Step::Retiring => Step::Retiring,
        journal::Step::Restoring => Step::Restoring,
        journal::Step::Rerouting => Step::Rerouting,
        journal::Step::Done => Step::Done,
    }
}
