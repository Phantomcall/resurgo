//! A small cluster in memory, with what matters to recovery: which copies really run, whatever virtax believes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use tokio::sync::Notify;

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

    pub fn named(&self, name: &str) -> Vec<&Machine> {
        self.machines.values().filter(|machine| machine.name == name).collect()
    }

    fn check_one_copy(&mut self) {
        let mut seen = BTreeMap::new();
        for id in self.executing.keys() {
            // The name is lost with the record, so ids keep it.
            let name = self.machines.get(id).map_or("?".to_owned(), |machine| machine.name.clone());
            if name == "?" || seen.insert(name.clone(), id.clone()).is_some() {
                self.breaches.push(format!("{id} ({name}) runs beside another copy or without a record"));
            }
        }
    }
}

/// Where Lifeline is killed: at which call, and whether that call still took effect.
#[derive(Clone, Copy, Debug)]
pub struct Kill {
    pub at: usize,
    pub after_effect: bool,
}

pub struct Shared {
    pub state: Mutex<State>,
    calls: AtomicUsize,
    kill: Mutex<Option<Kill>>,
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
            kill: Mutex::new(None),
            killed: Notify::new(),
        };
        Self(Arc::new(shared))
    }

    pub fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.state.lock().unwrap()
    }

    pub fn kill_at(&self, kill: Option<Kill>) {
        self.0.calls.store(0, Ordering::SeqCst);
        *self.0.kill.lock().unwrap() = kill;
    }

    async fn call<T>(&self, act: impl FnOnce(&mut State) -> T) -> T {
        let count = self.0.calls.fetch_add(1, Ordering::SeqCst);
        let kill = *self.0.kill.lock().unwrap();
        match kill {
            Some(kill) if count >= kill.at => {
                if count == kill.at {
                    if kill.after_effect {
                        act(&mut self.state());
                    }
                    self.0.killed.notify_one();
                }
                std::future::pending().await
            }
            _ => {
                tokio::time::sleep(Duration::from_millis(5)).await;
                act(&mut self.state())
            }
        }
    }
}

impl Power for Fake {
    async fn off(&self, worker: &str) -> Result<(), String> {
        self.call(|state| {
            if state.power_is_broken {
                return Err("the power control does not answer".to_owned());
            }
            state.powered_off.insert(worker.into());
            state.executing.retain(|_, on| on != worker);
            Ok(())
        })
        .await
    }

    async fn status(&self, worker: &str) -> PowerState {
        self.call(|state| match (state.power_is_broken, state.powered_off.contains(worker)) {
            (true, _) => PowerState::Unknown,
            (_, true) => PowerState::Off,
            _ => PowerState::On,
        })
        .await
    }
}

impl Cluster for Fake {
    async fn workers(&self) -> Answer<Vec<Worker>> {
        self.call(|state| Ok(state.workers.values().cloned().collect())).await
    }

    async fn machines(&self) -> Answer<Vec<Machine>> {
        self.call(|state| Ok(state.machines.values().cloned().collect())).await
    }

    async fn machine(&self, id: &str) -> Answer<Machine> {
        self.call(|state| state.machines.get(id).cloned().ok_or(Failure::Gone)).await
    }

    async fn points(&self, machine: &str) -> Answer<Vec<Point>> {
        self.call(|state| Ok(state.points.values().filter(|point| point.machine == machine).cloned().collect())).await
    }

    async fn capture(&self, machine: &Machine) -> Answer<String> {
        self.call(|state| {
            state.captures += 1;
            if !state.executing.contains_key(&machine.id) {
                return Err(Failure::Later("the worker does not answer".into()));
            }
            Ok(state.add_point(&machine.id, PointState::Keeping))
        })
        .await
    }

    async fn point_ready(&self, point: &str) -> Answer<()> {
        let takes = self.state().capture_takes;
        tokio::time::sleep(takes).await;
        self.call(|state| {
            let reachable = state.points.get(point).is_some_and(|point| state.executing.contains_key(&point.of));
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
        self.call(|state| {
            state.points.remove(point);
            Ok(())
        })
        .await
    }

    async fn ports(&self, machine: &str) -> Answer<Vec<Port>> {
        self.call(|state| {
            let to = state.routes.iter().filter(|(_, to)| *to == machine && state.machines.contains_key(*to));
            Ok(to.map(|(id, _)| Port { id: id.clone(), net: "eth0".into(), port: 8080, tcp: true }).collect())
        })
        .await
    }

    async fn copies(&self, recovery: &str) -> Answer<Vec<(String, String)>> {
        self.call(|state| {
            let copies = state.copies.iter().filter(|(_, (made_for, _))| made_for == recovery);
            Ok(copies.map(|(id, (_, of))| (of.clone(), id.clone())).collect())
        })
        .await
    }

    async fn copy_disk(&self, disk: &str, recovery: &str) -> Answer<String> {
        self.call(|state| {
            let id = state.id("dsk");
            state.copies.insert(id.clone(), (recovery.into(), disk.into()));
            Ok(id)
        })
        .await
    }

    async fn disk_ready(&self, disk: &str) -> Answer<()> {
        self.call(|state| if state.copies.contains_key(disk) { Ok(()) } else { Err(Failure::Gone) }).await
    }

    async fn remove_disk(&self, disk: &str) -> Answer<()> {
        self.call(|state| {
            state.copies.remove(disk);
            Ok(())
        })
        .await
    }

    async fn restore(&self, restore: Restore) -> Answer<String> {
        self.call(|state| {
            let point = state.points.get(&restore.point).cloned().ok_or(Failure::Gone)?;
            assert_eq!(restore.disks.len(), point.disks.len(), "every disk is restored");
            for (block, copy) in &restore.disks {
                let of = &state.copies[copy].1;
                assert!(point.disks.contains(&(block.clone(), of.clone())), "{block} got another point's disk");
            }
            let id = state.id("mch");
            let broken = state.broken_points.contains(&restore.point);
            let trapped = state.traps.remove(&restore.worker);
            let machine = Machine {
                id: id.clone(),
                name: restore.name,
                labels: restore.labels,
                tags: restore.tags,
                worker: (!broken).then(|| restore.worker.clone()),
                phase: if broken || trapped { Phase::Stopped } else { Phase::Running },
                nets: vec![Net { name: "eth0".into(), names: Vec::new() }],
                memory: point.memory,
                called_off: broken.then(|| "the point is broken".to_owned()),
            };
            state.machines.insert(id.clone(), machine);
            if !broken {
                state.executing.insert(id.clone(), restore.worker.clone());
            }
            state.check_one_copy();
            if trapped {
                // It is cut off with the machine running: only power can stop that copy.
                state.seem_dead(&restore.worker);
            }
            Ok(id)
        })
        .await
    }

    async fn force_stop(&self, machine: &str) -> Answer<()> {
        self.call(|state| {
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
        self.call(|state| {
            if state.machines.get(machine).is_some_and(|machine| machine.phase != Phase::Stopped) {
                return Err(Failure::Later("wrong phase: running".into()));
            }
            state.machines.remove(machine);
            state.check_one_copy();
            Ok(())
        })
        .await
    }

    async fn set_names(&self, machine: &str, net: &Net) -> Answer<()> {
        self.call(|state| {
            let machine = state.machines.get_mut(machine).ok_or(Failure::Gone)?;
            machine.nets.iter_mut().find(|one| one.name == net.name).unwrap().names = net.names.clone();
            Ok(())
        })
        .await
    }

    async fn route(&self, port: &Port, machine: &str) -> Answer<()> {
        self.call(|state| {
            state.routes.insert(port.id.clone(), machine.into());
            Ok(())
        })
        .await
    }

    async fn listens(&self, _: &str, _: u16) -> Answer<Option<bool>> {
        self.call(|state| Ok(Some(!state.nothing_listens))).await
    }
}
