//! A small cluster in memory, with what matters to recovery: which copies really run, whatever virtax believes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use tokio::sync::Notify;
use tokio::time::Instant;

use crate::cluster::*;
use crate::power::{Power, PowerState};

pub const MIB: u64 = 1 << 20;

#[derive(Default)]
pub struct State {
    pub machines: BTreeMap<String, Machine>,
    pub points: BTreeMap<String, Point>,
    /// Copies of disks: the recovery, the frozen disk.
    pub copies: BTreeMap<String, (String, String)>,
    pub workers: BTreeMap<String, Worker>,
    /// The machine each public port leads to.
    pub routes: BTreeMap<String, String>,
    /// The machines that really execute, with their worker.
    pub executing: BTreeMap<String, String>,
    pub powered_off: BTreeSet<String>,
    /// Points that no machine starts from.
    pub broken_points: BTreeSet<String>,
    /// Workers that die as soon as a machine is started on them.
    pub traps: BTreeSet<String>,
    pub power_is_broken: bool,
    pub nothing_listens: bool,
    pub names_cannot_move: bool,
    /// A worker that is cut off as soon as Lifeline asks whether the service on it answers.
    pub cut_off_when_asked: Option<String>,
    /// Until when the control server gives no answers.
    silent_until: Option<Instant>,
    /// When virtax will notice that a worker is off.
    dies_at: BTreeMap<String, Instant>,
    /// How many captures were asked for.
    pub captures: usize,
    pub capture_takes: Duration,
    /// Every breach of "one copy" seen.
    pub breaches: Vec<String>,
    next: u32,
}

impl State {
    fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}_{}", self.next)
    }

    pub fn add_worker(&mut self, name: &str, room_mib: u64) {
        let worker = Worker { name: name.into(), alive: true, open: true, room: Some(room_mib * MIB) };
        self.workers.insert(name.into(), worker);
    }

    pub fn add_machine(&mut self, name: &str, worker: &str) -> String {
        let id = self.id("mch");
        let machine = Machine {
            id: id.clone(),
            name: name.into(),
            labels: BTreeMap::from([(PROTECT.into(), "true".into()), ("team".into(), "shop".into())]),
            tags: vec!["tag".into()],
            worker: Some(worker.into()),
            phase: Phase::Running,
            nets: vec![Net { name: "eth0".into(), names: vec![name.into()] }],
            memory: 512 * MIB,
            called_off: None,
        };
        self.machines.insert(id.clone(), machine);
        self.executing.insert(id.clone(), worker.into());
        self.routes.insert(format!("port-{name}"), id.clone());
        id
    }

    pub fn add_point(&mut self, machine: &str, state: PointState) -> String {
        let id = self.id("pnt");
        let of = self.machines[machine].clone();
        let made = SystemTime::UNIX_EPOCH + Duration::from_secs(self.next.into());
        let disks = ["boot", "data"].map(|block| (block.to_owned(), format!("{id}-{block}"))).to_vec();
        let point = Point { id: id.clone(), machine: of.name, of: of.id, made, state, disks, memory: of.memory };
        self.points.insert(id.clone(), point);
        id
    }

    /// The worker's process is gone, and virtax has noticed.
    pub fn cut_power(&mut self, worker: &str) {
        self.powered_off.insert(worker.into());
        self.executing.retain(|_, on| on != worker);
        self.seem_dead(worker);
    }

    /// Only the network is gone: its machines run on.
    pub fn seem_dead(&mut self, worker: &str) {
        self.workers.get_mut(worker).unwrap().alive = false;
    }

    /// The network is back, and virtax sees again what runs there.
    pub fn come_back(&mut self, worker: &str) {
        self.workers.get_mut(worker).unwrap().alive = true;
        for machine in self.machines.values_mut().filter(|machine| self.executing.contains_key(&machine.id)) {
            machine.phase = Phase::Running;
        }
    }

    /// The worker boots, and starts the machines it still has from the beginning.
    pub fn power_on(&mut self, worker: &str) {
        self.powered_off.remove(worker);
        self.dies_at.remove(worker);
        self.workers.get_mut(worker).unwrap().alive = true;
        let has = |machine: &&Machine| machine.worker.as_deref() == Some(worker) && machine.phase == Phase::Running;
        self.executing.extend(self.machines.values().filter(has).map(|machine| (machine.id.clone(), worker.into())));
    }

    fn power_off(&mut self, worker: &str) {
        self.powered_off.insert(worker.into());
        self.executing.retain(|_, on| on != worker);
        if self.workers[worker].alive {
            self.dies_at.insert(worker.into(), Instant::now() + Duration::from_secs(15));
        }
    }

    fn reaches(&self, machine: &str) -> bool {
        self.executing.get(machine).is_some_and(|worker| self.workers[worker].alive)
    }

    pub fn named(&self, name: &str) -> Vec<&Machine> {
        self.machines.values().filter(|machine| machine.name == name).collect()
    }

    /// Whatever the records say, no two copies of a machine may run, and none without a record.
    fn check_one_copy(&mut self) {
        let mut names = BTreeSet::new();
        for id in self.executing.keys() {
            let breach = match self.machines.get(id) {
                None => format!("{id} runs without a record"),
                Some(machine) if !names.insert(&machine.name) => format!("{id} is a second {}", machine.name),
                Some(_) => continue,
            };
            self.breaches.push(breach);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Lifeline is killed.
    Kill,
    /// The control server gives no answers for longer than any step may take.
    Outage,
    /// The first worker is powered on again.
    Return,
}

/// What goes wrong, at which call, and whether that call still takes effect.
#[derive(Clone, Copy, Debug)]
pub struct Plan {
    pub trouble: Trouble,
    pub at: usize,
    pub after_effect: bool,
}

pub struct Shared {
    pub state: Mutex<State>,
    calls: AtomicUsize,
    plan: Mutex<Option<Plan>>,
    pub killed: Notify,
}

/// Both the cluster and the power control. Clones share everything.
#[derive(Clone)]
pub struct Fake(pub Arc<Shared>);

impl Fake {
    pub fn new(state: State) -> Self {
        let shared = Shared {
            state: Mutex::new(state),
            calls: AtomicUsize::new(0),
            plan: Mutex::new(None),
            killed: Notify::new(),
        };
        Self(Arc::new(shared))
    }

    pub fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap()
    }

    /// Counts calls from here on.
    pub fn plan(&self, plan: Option<Plan>) {
        self.0.calls.store(0, Ordering::SeqCst);
        *self.0.plan.lock().unwrap() = plan;
    }

    pub fn calls(&self) -> usize {
        self.0.calls.load(Ordering::SeqCst)
    }

    /// One call to virtax.
    async fn ask<T>(&self, act: impl FnOnce(&mut State) -> Answer<T>) -> Answer<T> {
        let lost = || Err(Failure::Unreachable("no control server answers".into()));
        self.call(true, act).await.unwrap_or_else(lost)
    }

    /// None when no answer comes back.
    async fn call<T>(&self, to_virtax: bool, act: impl FnOnce(&mut State) -> T) -> Option<T> {
        tokio::time::sleep(Duration::from_millis(5)).await;
        let count = self.0.calls.fetch_add(1, Ordering::SeqCst);
        let plan = *self.0.plan.lock().unwrap();
        if plan.is_some_and(|plan| plan.trouble == Trouble::Kill && count > plan.at) {
            std::future::pending::<()>().await;
        }
        let strikes =
            |after| plan.filter(|plan| plan.at == count && plan.after_effect == after).map(|plan| plan.trouble);
        if let Some(trouble) = strikes(false) {
            self.strike(trouble).await;
        }
        let answer = self.act(to_virtax, act);
        if let Some(trouble) = strikes(true) {
            self.strike(trouble).await;
            if to_virtax && trouble == Trouble::Outage {
                return None;
            }
        }
        answer
    }

    fn act<T>(&self, to_virtax: bool, act: impl FnOnce(&mut State) -> T) -> Option<T> {
        let mut state = self.state();
        let now = Instant::now();
        if to_virtax && state.silent_until.is_some_and(|until| now < until) {
            return None;
        }
        let noticed: Vec<_> = state.dies_at.extract_if(.., |_, at| *at <= now).collect();
        noticed.iter().for_each(|(worker, _)| state.seem_dead(worker));
        let answer = act(&mut state);
        state.check_one_copy();
        Some(answer)
    }

    async fn strike(&self, trouble: Trouble) {
        match trouble {
            Trouble::Kill => {
                self.0.killed.notify_one();
                std::future::pending().await
            }
            Trouble::Outage => self.state().silent_until = Some(Instant::now() + Duration::from_secs(70)),
            Trouble::Return => self.state().power_on("w0"),
        }
    }
}

impl Power for Fake {
    async fn off(&self, worker: &str) -> Result<(), String> {
        let off = self.call(false, |state| {
            if state.power_is_broken {
                return Err("the power control does not answer".to_owned());
            }
            state.power_off(worker);
            Ok(())
        });
        off.await.unwrap()
    }

    async fn status(&self, worker: &str) -> PowerState {
        let status = self.call(false, |state| match (state.power_is_broken, state.powered_off.contains(worker)) {
            (true, _) => PowerState::Unknown,
            (_, true) => PowerState::Off,
            _ => PowerState::On,
        });
        status.await.unwrap()
    }
}

impl Cluster for Fake {
    async fn workers(&self) -> Answer<Vec<Worker>> {
        self.ask(|state| Ok(state.workers.values().cloned().collect())).await
    }

    async fn machines(&self) -> Answer<Vec<Machine>> {
        self.ask(|state| Ok(state.machines.values().cloned().collect())).await
    }

    async fn machine(&self, id: &str) -> Answer<Machine> {
        self.ask(|state| state.machines.get(id).cloned().ok_or(Failure::Gone)).await
    }

    async fn points(&self, machine: &str) -> Answer<Vec<Point>> {
        self.ask(|state| Ok(state.points.values().filter(|point| point.machine == machine).cloned().collect())).await
    }

    async fn capture(&self, machine: &Machine) -> Answer<String> {
        self.ask(|state| {
            state.captures += 1;
            if !state.reaches(&machine.id) {
                return Err(Failure::Later("the worker does not answer".into()));
            }
            Ok(state.add_point(&machine.id, PointState::Keeping))
        })
        .await
    }

    async fn point_ready(&self, point: &str) -> Answer<()> {
        let takes = self.state().capture_takes;
        tokio::time::sleep(takes).await;
        self.ask(|state| {
            let reachable = state.points.get(point).is_some_and(|point| state.reaches(&point.of));
            let point = state.points.get_mut(point).ok_or(Failure::Gone)?;
            if !reachable {
                return Err(Failure::Later("still being kept".into()));
            }
            point.state = PointState::Ready;
            Ok(())
        })
        .await
    }

    async fn remove_point(&self, point: &str) -> Answer<()> {
        self.ask(|state| {
            state.points.remove(point);
            Ok(())
        })
        .await
    }

    async fn ports(&self, machine: &str) -> Answer<Vec<Port>> {
        self.ask(|state| {
            let to = state.routes.iter().filter(|(_, to)| *to == machine && state.machines.contains_key(*to));
            Ok(to.map(|(id, _)| Port { id: id.clone(), net: "eth0".into(), port: 8080, tcp: true }).collect())
        })
        .await
    }

    async fn copies(&self, recovery: &str) -> Answer<Vec<(String, String)>> {
        self.ask(|state| {
            let copies = state.copies.iter().filter(|(_, (made_for, _))| made_for == recovery);
            Ok(copies.map(|(id, (_, of))| (of.clone(), id.clone())).collect())
        })
        .await
    }

    async fn copy_disk(&self, disk: &str, recovery: &str) -> Answer<String> {
        self.ask(|state| {
            let id = state.id("dsk");
            state.copies.insert(id.clone(), (recovery.into(), disk.into()));
            Ok(id)
        })
        .await
    }

    async fn disk_ready(&self, disk: &str) -> Answer<()> {
        self.ask(|state| if state.copies.contains_key(disk) { Ok(()) } else { Err(Failure::Gone) }).await
    }

    async fn remove_disk(&self, disk: &str) -> Answer<()> {
        self.ask(|state| {
            state.copies.remove(disk);
            Ok(())
        })
        .await
    }

    async fn restore(&self, restore: Restore) -> Answer<String> {
        self.ask(|state| {
            let point = state.points.get(&restore.point).cloned().ok_or(Failure::Gone)?;
            assert_eq!(restore.disks.len(), point.disks.len(), "every disk is restored");
            for (block, copy) in &restore.disks {
                let of = &state.copies[copy].1;
                assert!(point.disks.contains(&(block.clone(), of.clone())), "{block} got another point's disk");
            }
            let id = state.id("mch");
            let broken = state.broken_points.contains(&restore.point);
            let trapped = state.traps.remove(&restore.worker);
            let there = state.workers[&restore.worker].alive && !state.powered_off.contains(&restore.worker);
            if there && !broken {
                state.executing.insert(id.clone(), restore.worker.clone());
            }
            if trapped {
                // It is cut off with the machine running: only power can stop that copy.
                state.seem_dead(&restore.worker);
            }
            let machine = Machine {
                id: id.clone(),
                name: restore.name,
                labels: restore.labels,
                tags: restore.tags,
                worker: (!broken).then_some(restore.worker),
                phase: if there && !broken && !trapped { Phase::Running } else { Phase::Stopped },
                nets: vec![Net { name: "eth0".into(), names: Vec::new() }],
                memory: point.memory,
                called_off: broken.then(|| "the point is broken".to_owned()),
            };
            state.machines.insert(id.clone(), machine);
            Ok(id)
        })
        .await
    }

    async fn force_stop(&self, machine: &str) -> Answer<()> {
        self.ask(|state| {
            let known = state.machines.get_mut(machine).ok_or(Failure::Gone)?;
            if known.phase == Phase::Stopped {
                return Err(Failure::Later("wrong phase: stopped".into()));
            }
            known.phase = Phase::Stopped;
            // The order only reaches a worker that is there.
            let on = known.worker.take().unwrap_or_default();
            if state.workers[&on].alive {
                state.executing.remove(machine);
            }
            Ok(())
        })
        .await
    }

    async fn remove_machine(&self, machine: &str) -> Answer<()> {
        self.ask(|state| {
            if state.machines.get(machine).is_some_and(|machine| machine.phase != Phase::Stopped) {
                return Err(Failure::Later("wrong phase: running".into()));
            }
            state.machines.remove(machine);
            Ok(())
        })
        .await
    }

    async fn set_names(&self, machine: &str, net: &Net) -> Answer<()> {
        self.ask(|state| {
            if state.names_cannot_move {
                return Err(Failure::Later("not now".into()));
            }
            let machine = state.machines.get_mut(machine).ok_or(Failure::Gone)?;
            machine.nets.iter_mut().find(|one| one.name == net.name).unwrap().names = net.names.clone();
            Ok(())
        })
        .await
    }

    async fn route(&self, port: &Port, machine: &str) -> Answer<()> {
        self.ask(|state| {
            state.routes.insert(port.id.clone(), machine.into());
            Ok(())
        })
        .await
    }

    async fn listens(&self, machine: &str, _: u16) -> Answer<Option<bool>> {
        self.ask(|state| {
            if let Some(worker) = state.cut_off_when_asked.take() {
                state.seem_dead(&worker);
            }
            if !state.reaches(machine) {
                return Err(Failure::Later("the machine's worker does not answer".into()));
            }
            Ok(Some(!state.nothing_listens))
        })
        .await
    }
}
