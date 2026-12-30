//! A small cluster in memory, with what matters to recovery: which copies really run, whatever virtax believes.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use tokio::sync::Notify;
use tokio::time::Instant;

use crate::cluster::*;
use crate::power::{Power, PowerState};
use crate::proxy::{Answered, Call, Heard, Proxy};
use crate::watch::ANSWERS;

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
    /// Which boot is in the memory of each machine and each point.
    pub boots: BTreeMap<String, u32>,
    /// The boot id in each of those memories. Linux makes it when it is first read.
    boot_ids: BTreeMap<String, u32>,
    /// Virtax cannot look inside the machines.
    pub closed_machines: bool,
    /// The machines do not say which boot they are in.
    pub mute_machines: bool,
    pub powered_off: BTreeSet<String>,
    /// Points that no machine starts from.
    pub broken_points: BTreeSet<String>,
    /// Workers that die as soon as a machine is started on them.
    pub traps: BTreeSet<String>,
    pub power_is_broken: bool,
    /// The one worker whose power control does not answer.
    pub stuck_power: Option<String>,
    pub nothing_listens: bool,
    pub names_cannot_move: bool,
    /// A worker that is cut off as soon as Lifeline asks whether the service on it answers.
    pub cut_off_when_asked: Option<String>,
    /// Until when the control server gives no answers.
    silent_until: Option<Instant>,
    /// Since when a worker that was away is back.
    back_since: BTreeMap<String, Instant>,
    /// Workers whose power Lifeline has cut.
    was_cut: BTreeSet<String>,
    /// When virtax will notice that a worker is off.
    dies_at: BTreeMap<String, Instant>,
    /// How many captures were asked for.
    pub captures: usize,
    pub capture_takes: Duration,
    /// Virtax calls a restored machine stopped for this long, until it runs.
    pub start_takes: Duration,
    /// When each of those runs.
    runs_at: BTreeMap<String, Instant>,
    /// The writes that each machine and each point has.
    pub writes: BTreeMap<String, BTreeSet<u32>>,
    /// The replies the strict proxy holds: the write, and the snapshot that covers it.
    pub held: BTreeMap<u32, Option<u64>>,
    /// The writes whose replies went out.
    pub confirmed: BTreeSet<u32>,
    /// The newest write that a client tried.
    pub tried: u32,
    /// The strict proxy catches up instead of holding replies.
    pub log: Option<Log>,
    /// Machines that virtax wants stopped, on workers that are off without virtax having noticed.
    to_stop: BTreeSet<String>,
    /// Servers that do not answer, by their worker's name, although virtax has not noticed.
    pub silent_servers: BTreeSet<String>,
    /// Healthy servers whose firewall drops what Lifeline asks on its usual port.
    pub walled: BTreeSet<String>,
    /// How often a server that is there was asked on its other port, and how often the power switch was asked.
    pub asked_elsewhere: usize,
    pub asked_the_switch: usize,
    pub proxy_is_silent: bool,
    /// The proxy hears of a snapshot only after Lifeline has given up waiting for its answer.
    pub proxy_is_late: bool,
    /// Every breach of "one copy" seen.
    pub breaches: Vec<String>,
    next: u32,
}

/// What the strict proxy remembers when it catches up.
#[derive(Default)]
pub struct Log {
    /// The writes, in order.
    writes: Vec<u32>,
    /// How many of them each snapshot has.
    marks: BTreeMap<u64, usize>,
    /// While a snapshot is taken: since when.
    pause: Option<(u64, Instant)>,
    /// Nobody may reach the service: before the first snapshot, and until a new copy has caught up.
    is_open: bool,
    /// A write is under way to a server that does not answer.
    is_stuck: bool,
    /// The last copy that took over, and what it heard.
    copy: Option<(String, Option<Heard>)>,
}

impl State {
    fn id(&mut self, kind: &str) -> String {
        self.next += 1;
        format!("{kind}_{}", self.next)
    }

    pub fn add_worker(&mut self, name: &str, room_mib: u64) {
        let worker = Worker {
            name: name.into(),
            address: None,
            alive: true,
            certain: false,
            open: true,
            room: Some(room_mib * MIB),
        };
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
        self.boots.insert(id.clone(), self.next);
        self.routes.insert(format!("port-{name}"), id.clone());
        id
    }

    pub fn add_point(&mut self, machine: &str, state: PointState) -> String {
        let id = self.id("pnt");
        let of = self.machines[machine].clone();
        let made = SystemTime::UNIX_EPOCH + Duration::from_secs(self.next.into());
        let disks = ["boot", "data"].map(|block| (block.to_owned(), format!("{id}-{block}"))).to_vec();
        let (memory, snapshot) = (of.memory, None);
        let point = Point { id: id.clone(), machine: of.name, of: of.id, snapshot, made, state, disks, memory };
        self.points.insert(id.clone(), point);
        self.writes.insert(id.clone(), self.writes.get(machine).cloned().unwrap_or_default());
        self.boots.insert(id.clone(), self.boots.get(machine).copied().unwrap_or_default());
        self.copy_boot_id(machine, &id);
        id
    }

    fn copy_boot_id(&mut self, from: &str, to: &str) {
        if let Some(known) = self.boot_ids.get(from).copied() {
            self.boot_ids.insert(to.into(), known);
        }
    }

    /// A client's write, through the strict proxy and the public port.
    pub fn write(&mut self, write: u32) {
        let shop = self.routes["port-shop"].clone();
        let reached = self.reaches(&shop);
        self.tried = write;
        if let Some(log) = &mut self.log {
            if log.pause.is_some_and(|(_, since)| since.elapsed() > Duration::from_secs(15)) {
                let (number, _) = log.pause.take().unwrap();
                log.marks.remove(&number);
            }
            if !log.is_open || log.is_stuck || log.pause.is_some() {
                return;
            }
            log.writes.push(write);
            if log.copy.as_ref().is_some_and(|(copy, _)| *copy != shop) {
                self.breaches.push(format!("write {write} went to {shop}, which has not caught up"));
            }
            if reached {
                self.confirmed.insert(write);
                self.carry_out(&shop, write);
            } else {
                self.log.as_mut().unwrap().is_stuck = true;
            }
            return;
        }
        if self.reaches(&shop) {
            self.writes.entry(shop).or_default().insert(write);
            self.held.insert(write, None);
        }
    }

    fn carry_out(&mut self, machine: &str, write: u32) {
        if !self.writes.entry(machine.into()).or_default().insert(write) {
            self.breaches.push(format!("write {write} was carried out twice"));
        }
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
        for id in std::mem::take(&mut self.to_stop) {
            if let Some(machine) = self.machines.get_mut(&id) {
                (machine.phase, machine.worker) = (Phase::Stopped, None);
            }
        }
    }

    /// The worker loses its power. Virtax notices 15 seconds later, and Lifeline's own watch at once.
    pub fn pull_the_plug(&mut self, worker: &str) {
        self.powered_off.insert(worker.into());
        self.silent_servers.insert(worker.into());
        self.executing.retain(|_, on| on != worker);
        self.dies_at.insert(worker.into(), Instant::now() + Duration::from_secs(15));
    }

    /// The network is back, and virtax sees again what runs there.
    pub fn come_back(&mut self, worker: &str) {
        self.back_since.insert(worker.into(), Instant::now());
        self.workers.get_mut(worker).unwrap().alive = true;
        for machine in self.machines.values_mut().filter(|machine| self.executing.contains_key(&machine.id)) {
            machine.phase = Phase::Running;
        }
    }

    /// The worker boots, and starts the machines it still has from the beginning.
    pub fn power_on(&mut self, worker: &str) {
        self.powered_off.remove(worker);
        self.silent_servers.remove(worker);
        self.dies_at.remove(worker);
        self.back_since.insert(worker.into(), Instant::now());
        self.workers.get_mut(worker).unwrap().alive = true;
        // It hears first which of its machines shall not run any more.
        for id in std::mem::take(&mut self.to_stop) {
            if let Some(machine) = self.machines.get_mut(&id) {
                (machine.phase, machine.worker) = (Phase::Stopped, None);
            }
        }
        let has = |machine: &&Machine| machine.worker.as_deref() == Some(worker) && machine.phase == Phase::Running;
        for machine in self.machines.values().filter(has) {
            if self.executing.insert(machine.id.clone(), worker.into()).is_none() {
                self.next += 1;
                self.boots.insert(machine.id.clone(), self.next);
                self.boot_ids.remove(&machine.id);
            }
        }
    }

    /// The worker loses power and is back before virtax notices anything.
    pub fn restart(&mut self, worker: &str) {
        for (machine, _) in self.executing.extract_if(.., |_, on| on == worker) {
            self.writes.remove(&machine);
        }
        self.power_on(worker);
    }

    pub fn lifeline_cut(&self, worker: &str) -> bool {
        self.was_cut.contains(worker)
    }

    /// The worker's process is gone. Virtax notices 15 seconds later.
    pub fn power_off(&mut self, worker: &str) {
        // One that came back this very moment cannot be known. One that boots after its power was cut may be cut again.
        let just_back = self.back_since.get(worker).is_some_and(|since| since.elapsed() < Duration::from_millis(100));
        let seems_well = self.workers[worker].alive && !self.silent_servers.contains(worker);
        if seems_well && !just_back && !self.was_cut.contains(worker) {
            self.breaches.push(format!("the power of {worker} was cut, and it was healthy"));
        }
        self.was_cut.insert(worker.into());
        self.powered_off.insert(worker.into());
        self.executing.retain(|_, on| on != worker);
        if self.workers[worker].alive {
            self.dies_at.insert(worker.into(), Instant::now() + Duration::from_secs(15));
        }
    }

    fn no_power_control(&self, worker: &str) -> bool {
        self.power_is_broken || self.stuck_power.as_deref() == Some(worker)
    }

    fn reaches(&self, machine: &str) -> bool {
        let on = self.executing.get(machine);
        on.is_some_and(|worker| self.workers[worker].alive && !self.silent_servers.contains(worker))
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
    async fn is_there(&self, address: &str) -> bool {
        let is_there = {
            let state = self.state();
            !state.silent_servers.contains(address) && !state.powered_off.contains(address)
        };
        // An answer takes a moment, and none takes as long as Lifeline waits.
        tokio::time::sleep(if is_there { Duration::from_millis(1) } else { ANSWERS }).await;
        is_there
    }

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
        let started: Vec<_> = state.runs_at.extract_if(.., |_, at| *at <= now).collect();
        for (id, _) in started {
            if !state.executing.contains_key(&id) {
                continue;
            }
            if let Some(machine) = state.machines.get_mut(&id) {
                machine.phase = Phase::Running;
            }
        }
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
            if state.no_power_control(worker) {
                return Err("the power control does not answer".to_owned());
            }
            state.power_off(worker);
            Ok(())
        });
        off.await.unwrap()
    }

    async fn status(&self, worker: &str) -> PowerState {
        self.state().asked_the_switch += 1;
        let status =
            self.call(false, |state| match (state.no_power_control(worker), state.powered_off.contains(worker)) {
                (true, _) => PowerState::Unknown,
                (_, true) => PowerState::Off,
                _ => PowerState::On,
            });
        status.await.unwrap()
    }
}

impl State {
    /// What the proxy does, as section 8 of the PRD describes it.
    fn proxy(&mut self, call: Call) -> Result<String, String> {
        if self.log.is_some() {
            return self.log_takes(call);
        }
        match call {
            Call::Waiting | Call::Failed(_) | Call::Recovering(_) => {}
            Call::Covered => return Ok("null".into()),
            Call::Starting(number) => {
                self.held.values_mut().for_each(|covered| _ = covered.get_or_insert(number));
            }
            Call::Ready(number) => {
                let covered = |_: &u32, by: &mut Option<u64>| by.is_some_and(|by| by <= number);
                let out: Vec<_> = self.held.extract_if(.., covered).collect();
                self.confirmed.extend(out.into_iter().map(|(write, _)| write));
            }
            Call::Recovered => self.held.clear(),
            Call::CaughtUp(..) => {
                self.held.clear();
                return Ok("null".into());
            }
        }
        Ok(String::new())
    }

    fn log_takes(&mut self, call: Call) -> Result<String, String> {
        let shop = self.routes["port-shop"].clone();
        let is_there = self.reaches(&shop);
        let log = self.log.as_mut().unwrap();
        match call {
            Call::Waiting | Call::Recovered => {}
            Call::Starting(_) if log.is_stuck => return Err("a write is under way".into()),
            Call::Starting(number) => {
                if let Some((given_up, _)) = log.pause.replace((number, Instant::now())) {
                    log.marks.remove(&given_up);
                }
                log.marks.insert(number, log.writes.len());
            }
            Call::Ready(number) => {
                log.is_open |= log.marks.contains_key(&number);
                log.pause = None;
            }
            Call::Failed(number) => {
                log.marks.remove(&number);
                log.pause = None;
            }
            Call::Covered => return Ok(format!("{:?}", log.marks.keys().collect::<Vec<_>>())),
            Call::Recovering(copy) => {
                if log.copy.as_ref().is_none_or(|(known, _)| *known != copy) {
                    log.copy = Some((copy, None));
                    (log.is_open, log.is_stuck, log.pause) = (false, false, None);
                }
            }
            Call::CaughtUp(copy, snapshot) => {
                let Some((known, heard)) = &log.copy else { return Err("nobody takes over".into()) };
                if *known != copy || shop != copy {
                    self.breaches.push(format!("{copy} shall catch up, and clients are led to {shop}"));
                    return Err("another copy takes over".into());
                }
                if !is_there {
                    return Err("the new copy does not answer".into());
                }
                let mut heard = *heard;
                if heard.is_none() {
                    let from = match snapshot {
                        Some(number) => *log.marks.get(&number).ok_or("that snapshot is not known")?,
                        None => log.writes.len(),
                    };
                    let again = log.writes[from..].to_vec();
                    heard = Some(Heard { writes: again.len() as u64, differed: 0 });
                    log.copy = Some((copy.clone(), heard));
                    log.is_open = snapshot.is_some();
                    for write in again {
                        self.carry_out(&copy, write);
                        self.confirmed.insert(write);
                    }
                }
                return Ok(serde_json::to_string(&heard).unwrap());
            }
        }
        Ok(String::new())
    }
}

impl Proxy for Fake {
    fn send(&self, call: Call) -> Answered<'_> {
        Box::pin(async move {
            while call == Call::Waiting && self.state().held.is_empty() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            if self.state().proxy_is_late && matches!(call, Call::Starting(_)) {
                let (fake, call) = (self.clone(), call.clone());
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(5080)).await;
                    fake.state().proxy(call)
                });
                std::future::pending::<()>().await;
            }
            let answer = self.call(false, |state| {
                if state.proxy_is_silent {
                    return Err("nobody is there".to_owned());
                }
                state.proxy(call)
            });
            answer.await.unwrap()
        })
    }
}

impl Cluster for Fake {
    async fn workers(&self) -> Answer<Vec<Worker>> {
        self.ask(|state| Ok(state.workers.values().cloned().collect())).await
    }

    async fn answers(&self, address: &str) -> bool {
        !self.state().walled.contains(address) && self.is_there(address).await
    }

    async fn answers_elsewhere(&self, address: &str) -> bool {
        let is_there = self.is_there(address).await;
        self.state().asked_elsewhere += usize::from(is_there);
        is_there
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

    async fn capture(&self, machine: &Machine, snapshot: Option<u64>) -> Answer<String> {
        self.ask(|state| {
            state.captures += 1;
            if !state.reaches(&machine.id) {
                return Err(Failure::Later("the worker does not answer".into()));
            }
            let point = state.add_point(&machine.id, PointState::Keeping);
            state.points.get_mut(&point).unwrap().snapshot = snapshot;
            Ok(point)
        })
        .await
    }

    async fn point_ready(&self, point: &str) -> Answer<SystemTime> {
        let takes = self.state().capture_takes;
        tokio::time::sleep(takes).await;
        self.ask(|state| {
            let reachable = state.points.get(point).is_some_and(|point| state.reaches(&point.of));
            let point = state.points.get_mut(point).ok_or(Failure::Gone)?;
            if !reachable {
                return Err(Failure::Later("still being kept".into()));
            }
            point.state = PointState::Ready;
            Ok(point.made)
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
            let at_once = state.start_takes.is_zero();
            if there && !broken && !trapped && !at_once {
                state.runs_at.insert(id.clone(), Instant::now() + state.start_takes);
            }
            let machine = Machine {
                id: id.clone(),
                name: restore.name,
                labels: restore.labels,
                tags: restore.tags,
                worker: (!broken).then_some(restore.worker),
                phase: if there && !broken && !trapped && at_once { Phase::Running } else { Phase::Stopped },
                nets: vec![Net { name: "eth0".into(), names: Vec::new() }],
                memory: point.memory,
                called_off: broken.then(|| "the point is broken".to_owned()),
            };
            state.machines.insert(id.clone(), machine);
            state.writes.insert(id.clone(), state.writes[&restore.point].clone());
            state.boots.insert(id.clone(), state.boots[&restore.point]);
            state.copy_boot_id(&restore.point, &id);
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
            let on = known.worker.clone().unwrap_or_default();
            if state.workers[&on].alive && state.powered_off.contains(&on) {
                // Virtax waits for the worker's word.
                state.to_stop.insert(machine.into());
                return Ok(());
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

    async fn boot(&self, machine: &str) -> Answer<Option<String>> {
        self.ask(|state| match state.boots.get(machine) {
            _ if state.closed_machines => Ok(None),
            Some(_) if state.reaches(machine) && !state.mute_machines => {
                state.next += 1;
                let new = state.next;
                Ok(Some(state.boot_ids.entry(machine.into()).or_insert(new).to_string()))
            }
            _ => Err(Failure::Later("the machine does not answer".into())),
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
