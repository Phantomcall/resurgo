use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use resurgo_api::Source;
use resurgo_api::live::{Live, Member, Members};
use resurgo_api::model::{Health, MachineState, Outcome, Power, Snapshot};
use resurgo_lifeline::cluster::{
    Answer, Cluster, Failure, Machine, Net, PROTECT, Phase, Point, PointState, Port, Restore, Worker,
};
use resurgo_lifeline::config::{Config, PowerCommands};
use resurgo_lifeline::journal::{self, Journal, Recovery, StepAt};
use resurgo_lifeline::power::{Power as PowerTrait, PowerState};
use tokio::net::TcpListener;

/// What virtax would say. Tests change it between reads.
#[derive(Clone, Default)]
struct World {
    machines: Vec<Machine>,
    points: Vec<Point>,
    members: Vec<Member>,
    /// When set, listing the machines fails with this.
    broken: Option<String>,
    /// How long each answer takes.
    slow: Duration,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<World>>);

impl Fake {
    async fn world(&self) -> World {
        let world = self.0.lock().unwrap().clone();
        tokio::time::sleep(world.slow).await;
        world
    }
}

fn no<T>() -> Answer<T> {
    Err(Failure::Refused("not in this test".into()))
}

impl Cluster for Fake {
    async fn workers(&self) -> Answer<Vec<Worker>> {
        let world = self.world().await;
        let worker = |member: &Member| Worker {
            name: member.name.clone(),
            address: None,
            alive: member.alive,
            certain: false,
            open: true,
            room: Some(1 << 40),
        };
        Ok(world.members.iter().map(worker).collect())
    }
    async fn answers(&self, _: &str) -> bool {
        false
    }

    async fn answers_elsewhere(&self, _: &str) -> bool {
        false
    }
    async fn machines(&self) -> Answer<Vec<Machine>> {
        let world = self.world().await;
        match world.broken {
            Some(why) => Err(Failure::Unreachable(why)),
            None => Ok(world.machines),
        }
    }
    async fn machine(&self, _: &str) -> Answer<Machine> {
        no()
    }
    async fn points(&self, machine: &str) -> Answer<Vec<Point>> {
        Ok(self.world().await.points.into_iter().filter(|point| point.machine == machine).collect())
    }
    async fn capture(&self, _: &Machine, _: Option<u64>) -> Answer<String> {
        no()
    }
    async fn point_ready(&self, _: &str) -> Answer<SystemTime> {
        no()
    }
    async fn remove_point(&self, _: &str) -> Answer<()> {
        no()
    }
    async fn ports(&self, _: &str) -> Answer<Vec<Port>> {
        no()
    }
    async fn copies(&self, _: &str) -> Answer<Vec<(String, String)>> {
        no()
    }
    async fn copy_disk(&self, _: &str, _: &str) -> Answer<String> {
        no()
    }
    async fn disk_ready(&self, _: &str) -> Answer<()> {
        no()
    }
    async fn remove_disk(&self, _: &str) -> Answer<()> {
        no()
    }
    async fn restore(&self, _: Restore) -> Answer<String> {
        no()
    }
    async fn force_stop(&self, _: &str) -> Answer<()> {
        no()
    }
    async fn remove_machine(&self, _: &str) -> Answer<()> {
        no()
    }
    async fn set_names(&self, _: &str, _: &Net) -> Answer<()> {
        no()
    }
    async fn route(&self, _: &Port, _: &str) -> Answer<()> {
        no()
    }
    async fn listens(&self, _: &str, _: u16) -> Answer<Option<bool>> {
        no()
    }
    async fn boot(&self, _: &str) -> Answer<Option<String>> {
        no()
    }
}

impl Members for Fake {
    async fn members(&self) -> Result<Vec<Member>, String> {
        Ok(self.world().await.members)
    }
}

/// Answers each worker's power from a table, after `takes`.
#[derive(Clone)]
struct Powers {
    states: Arc<Mutex<BTreeMap<String, PowerState>>>,
    takes: Duration,
}

impl PowerTrait for Powers {
    async fn off(&self, _: &str) -> Result<(), String> {
        Err("never in these tests".into())
    }
    async fn status(&self, worker: &str) -> PowerState {
        tokio::time::sleep(self.takes).await;
        self.states.lock().unwrap().get(worker).copied().unwrap_or(PowerState::Unknown)
    }
}

fn machine(name: &str, worker: &str, labelled: bool) -> Machine {
    let labels = if labelled { BTreeMap::from([(PROTECT.to_owned(), "true".to_owned())]) } else { BTreeMap::new() };
    Machine {
        id: format!("mch_{name}"),
        name: name.into(),
        labels,
        tags: vec![],
        worker: Some(worker.into()),
        phase: Phase::Running,
        nets: vec![],
        memory: 512 << 20,
        called_off: None,
    }
}

fn point(id: &str, of: &Machine, made: SystemTime) -> Point {
    Point {
        id: id.into(),
        machine: of.name.clone(),
        of: of.id.clone(),
        snapshot: None,
        made,
        state: PointState::Ready,
        disks: vec![],
        memory: of.memory,
    }
}

fn config(state_dir: &Path, strict: bool, workers: &[&str]) -> Config {
    let power = workers
        .iter()
        .map(|worker| {
            (worker.to_string(), PowerCommands { off: "false".into(), on: "false".into(), status: "false".into() })
        })
        .collect();
    Config {
        snapshot_every: Duration::from_secs(5),
        keep_ready: 3,
        confirm_after: Duration::from_secs(5),
        dead_after: Duration::from_secs(30),
        silent_after: Duration::from_secs(3),
        watch_port: 9,
        strict,
        proxy: "http://127.0.0.1:7700".into(),
        state_dir: state_dir.to_owned(),
        status_listen: "127.0.0.1:7600".into(),
        power,
    }
}

fn member(name: &str, alive: bool, at: &str) -> Member {
    Member { name: name.into(), alive, at: at.into() }
}

struct Setup {
    world: Fake,
    powers: Powers,
    live: Live<Fake, Fake>,
    _state: tempfile::TempDir,
}

fn setup(world: World, strict: bool, recoveries: &[Recovery]) -> Setup {
    let state = tempfile::tempdir().unwrap();
    if !recoveries.is_empty() {
        let journal = Journal::open(state.path()).unwrap();
        recoveries.iter().for_each(|recovery| journal.save(recovery).unwrap());
    }
    let names: Vec<_> = world.members.iter().map(|member| member.name.as_str()).collect();
    let config = config(state.path(), strict, &names);
    let fake = Fake(Arc::new(Mutex::new(world)));
    let powers = Powers { states: Default::default(), takes: Duration::ZERO };
    let live = Live::start(fake.clone(), fake.clone(), powers.clone(), config, 22);
    Setup { world: fake, powers, live, _state: state }
}

async fn read(live: &mut Live<Fake, Fake>) -> Snapshot {
    live.read(Timestamp::now()).await.unwrap()
}

/// An address that is kept for examples, so no server has it.
const NOBODY: &str = "192.0.2.1:22";

fn two_workers() -> Vec<Member> {
    vec![member("worker-0", true, NOBODY), member("worker-1", true, NOBODY)]
}

#[tokio::test]
async fn machines_without_the_label_are_listed_as_not_protected() {
    let shop = machine("shop", "worker-0", true);
    let made = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_400_000);
    let world = World {
        points: vec![point("pnt_new", &shop, made), point("pnt_old", &shop, made - Duration::from_secs(5))],
        machines: vec![shop, machine("scratch", "worker-1", false)],
        members: two_workers(),
        ..World::default()
    };
    let mut setup = setup(world, false, &[]);
    let snapshot = read(&mut setup.live).await;
    let names: Vec<_> = snapshot.status.machines.iter().map(|machine| machine.name.as_str()).collect();
    assert_eq!(names, ["scratch", "shop"]);

    let shop = &snapshot.status.machines[1];
    assert_eq!(shop.state, MachineState::Protected);
    assert_eq!(shop.last_ready_point.as_deref(), Some("pnt_new"), "the newest ready point");
    assert_eq!(shop.last_ready_at, Some(Timestamp::from_second(1_798_400_000).unwrap()));
    assert_eq!((shop.worker.as_deref(), shop.warning.as_deref()), (Some("worker-0"), None));

    let scratch = &snapshot.status.machines[0];
    assert_eq!(scratch.state, MachineState::Unprotected);
    assert_eq!((scratch.worker.as_deref(), scratch.last_ready_point.as_ref()), (Some("worker-1"), None));
}

#[tokio::test]
async fn strict_only_while_exactly_one_machine_has_the_label() {
    let one = World {
        machines: vec![machine("ledger", "worker-1", true), machine("scratch", "worker-0", false)],
        members: two_workers(),
        ..World::default()
    };
    let strict = |snapshot: &Snapshot| -> Vec<(String, bool)> {
        snapshot.status.machines.iter().map(|machine| (machine.name.clone(), machine.strict)).collect()
    };
    let mut on = setup(one.clone(), true, &[]);
    assert_eq!(strict(&read(&mut on.live).await), [("ledger".into(), true), ("scratch".into(), false)]);

    let mut off = setup(one, false, &[]);
    assert!(strict(&read(&mut off.live).await).iter().all(|(_, strict)| !strict), "strict = false in resurgo.toml");

    // A second labelled machine, even one that can't be protected, turns strict mode off for both.
    let mut stopped = machine("cache", "worker-0", true);
    stopped.phase = Phase::Stopped;
    {
        let mut world = on.world.0.lock().unwrap();
        let snapshot = point("pnt_1", &world.machines[0], SystemTime::now());
        world.points.push(snapshot);
        world.machines.push(stopped);
    }
    let both = read(&mut on.live).await;
    assert!(strict(&both).iter().all(|(_, strict)| !strict));
    // Lifeline then releases no reply. Without this warning, the page would look calm while every client waits.
    let ledger = both.status.machines.iter().find(|machine| machine.name == "ledger").unwrap();
    let warning = ledger.warning.as_deref().expect("strict mode covers one machine");
    assert!(warning.contains("no client gets a reply") && warning.contains("Next: "), "{warning}");
}

#[tokio::test]
async fn a_machine_can_have_two_warnings() {
    let cart = Machine { memory: 1 << 50, ..machine("cart", "worker-0", true) };
    let machines = vec![machine("shop", "worker-1", true), cart];
    let points = machines.iter().map(|of| point(&format!("pnt_{}", of.name), of, SystemTime::now())).collect();
    let mut on = setup(World { machines, points, members: two_workers(), ..World::default() }, true, &[]);
    let snapshot = read(&mut on.live).await;
    let [cart, shop] = &snapshot.status.machines[..] else { panic!("{:?}", snapshot.status.machines) };
    let [cart, shop] = [cart, shop].map(|one| one.warning.as_deref().expect("strict mode covers one machine"));

    // The page shows a text that several machines share only once, so it has to be the same for all of them.
    let rest = cart.strip_prefix(shop).unwrap_or_else(|| panic!("{cart}\n{shop}"));
    assert!(shop.contains("(cart, shop), so no client gets a reply") && shop.ends_with("off all but one."), "{shop}");
    assert!(rest.starts_with(" cart would not come back if worker-0 died: ") && rest.contains(". Next: "), "{rest}");
}

fn saved(id: &str, machine: &Machine, started: i64, steps: &[journal::Step], result: journal::Outcome) -> Recovery {
    let at = |n: usize| Timestamp::from_second(started + n as i64).unwrap();
    let done = result == journal::Outcome::Done;
    Recovery {
        id: id.into(),
        machine: machine.name.clone(),
        from: Some("worker-0".into()),
        to: done.then(|| "worker-1".into()),
        point: done.then(|| "pnt_1".into()),
        result,
        reason: (result == journal::Outcome::Failed).then(|| "cannot confirm that worker-0 is off".into()),
        steps: steps.iter().enumerate().map(|(n, &step)| StepAt { step, at: at(n) }).collect(),
        request: None,
        only_point: None,
        old: machine.clone(),
        ids: Some(vec![machine.id.clone()]),
        ports: vec![],
        tried: vec![],
        new_machine: None,
        may_retry: false,
        retired: done,
        left_behind: false,
        snapshot: None,
        heard: None,
        refused: false,
        called_off: false,
        cuts: BTreeMap::new(),
        after_failure: false,
        restarted: false,
    }
}

#[tokio::test]
async fn recoveries_come_from_lifelines_journal_newest_first() {
    use journal::Step::*;
    let shop = machine("shop", "worker-1", true);
    let older = saved(
        "rec_0001",
        &shop,
        1_798_400_000,
        &[Suspected, Fencing, Choosing, Retiring, Restoring, Rerouting, Done],
        journal::Outcome::Done,
    );
    let mut newer = saved("rec_0002", &shop, 1_798_400_100, &[Suspected, Fencing], journal::Outcome::Failed);
    newer.restarted = true;
    newer.may_retry = true;
    let world = World { machines: vec![shop], members: two_workers(), ..World::default() };
    let mut setup = setup(world, false, &[older, newer]);
    let snapshot = read(&mut setup.live).await;

    let ids: Vec<_> = snapshot.recoveries.iter().map(|recovery| recovery.id.as_str()).collect();
    assert_eq!(ids, ["rec_0002", "rec_0001"]);
    let newest = &snapshot.recoveries[0];
    assert_eq!(newest.result, Outcome::Failed);
    assert!(newest.restarted && newest.may_retry && !newest.refused && !newest.called_off);
    assert_eq!(newest.reason.as_deref(), Some("cannot confirm that worker-0 is off"));
    let oldest = &snapshot.recoveries[1];
    assert_eq!((oldest.result, oldest.steps.len()), (Outcome::Done, 7));
    assert_eq!(oldest.steps[6].at, Timestamp::from_second(1_798_400_006).unwrap());
    assert_eq!(oldest.to.as_deref(), Some("worker-1"));
}

#[tokio::test]
async fn each_worker_is_checked_once_a_second_and_its_power_read_outside_the_reads() {
    let answering = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let at = answering.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((stream, _)) = answering.accept().await {
            drop(stream);
        }
    });
    let world = World {
        machines: vec![machine("shop", "worker-0", true)],
        members: vec![member("worker-0", true, &at), member("worker-1", false, NOBODY)],
        ..World::default()
    };
    let mut setup = setup(world, false, &[]);
    setup
        .powers
        .states
        .lock()
        .unwrap()
        .extend([("worker-0".into(), PowerState::On), ("worker-1".into(), PowerState::Off)]);

    let first = read(&mut setup.live).await;
    assert_eq!(first.status.workers[0].last_heard_at, None, "nothing checked yet");
    tokio::time::sleep(Duration::from_millis(1_200)).await;
    let later = read(&mut setup.live).await;
    let workers: Vec<_> =
        later.status.workers.iter().map(|worker| (worker.name.as_str(), worker.health, worker.power)).collect();
    assert_eq!(workers, [("worker-0", Health::Alive, Power::On), ("worker-1", Health::Dead, Power::Off)]);
    let heard = later.status.workers[0].last_heard_at.expect("worker-0 answers the check");
    assert!(Timestamp::now().duration_since(heard).as_secs_f64() < 1.5, "{heard}");
    assert_eq!(later.status.workers[1].last_heard_at, None, "worker-1 never answers");
}

#[tokio::test]
async fn a_slow_power_command_never_slows_a_read() {
    let world = World { machines: vec![machine("shop", "worker-0", true)], members: two_workers(), ..World::default() };
    let state = tempfile::tempdir().unwrap();
    let fake = Fake(Arc::new(Mutex::new(world)));
    // `scripts/power status` starts sudo and pgrep for each worker. Here it takes 3 s.
    let powers = Powers { states: Default::default(), takes: Duration::from_secs(3) };
    let mut live = Live::start(fake.clone(), fake, powers, config(state.path(), false, &["worker-0", "worker-1"]), 22);
    tokio::time::sleep(Duration::from_millis(100)).await;
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let snapshot = read(&mut live).await;
        assert!(started.elapsed() < Duration::from_millis(200), "a read took {:?}", started.elapsed());
        assert!(snapshot.status.workers.iter().all(|worker| worker.power == Power::Unknown), "no answer yet");
    }
}

#[tokio::test]
async fn when_virtax_cant_be_asked_the_read_says_why() {
    let world = World { members: two_workers(), broken: Some("no leader".into()), ..World::default() };
    let mut setup = setup(world, false, &[]);
    let error = setup.live.read(Timestamp::now()).await.unwrap_err();
    assert!(error.contains("cannot list the machines") && error.contains("no leader"), "{error}");
}

/// The power of worker-0 is never known, because its command hangs.
struct Hangs;

impl PowerTrait for Hangs {
    async fn off(&self, _: &str) -> Result<(), String> {
        Err("never in these tests".into())
    }
    async fn status(&self, worker: &str) -> PowerState {
        if worker == "worker-0" {
            std::future::pending::<()>().await;
        }
        PowerState::Off
    }
}

#[tokio::test]
async fn a_power_command_that_hangs_holds_up_no_other_worker() {
    let state = tempfile::tempdir().unwrap();
    let fake = Fake(Arc::new(Mutex::new(World { members: two_workers(), ..World::default() })));
    let mut live = Live::start(fake.clone(), fake, Hangs, config(state.path(), false, &["worker-0", "worker-1"]), 22);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let power: Vec<_> = read(&mut live).await.status.workers.iter().map(|worker| worker.power).collect();
    assert_eq!(power, [Power::Unknown, Power::Off]);
}

#[tokio::test]
async fn slow_answers_from_virtax_still_make_a_read_and_a_silent_virtax_is_named() {
    let slow = |slow| World {
        machines: (0..4).map(|n| machine(&format!("shop-{n}"), "worker-0", true)).collect(),
        members: two_workers(),
        slow,
        ..World::default()
    };
    let mut slowly = setup(slow(Duration::from_millis(250)), false, &[]);
    let answer = tokio::time::timeout(resurgo_api::READ_LIMIT, slowly.live.read(Timestamp::now())).await;
    assert!(answer.expect("a read may take 1 s").is_ok());

    let mut silent = setup(slow(Duration::from_secs(60)), false, &[]);
    let answer = tokio::time::timeout(resurgo_api::READ_LIMIT, silent.live.read(Timestamp::now())).await;
    let why = answer.expect("it gives up by itself").unwrap_err();
    assert!(why.contains("virtax"), "{why}");
}

#[tokio::test]
async fn each_state_and_warning_reaches_the_control_room() {
    use journal::Step::*;
    let [failed, moving, big] = ["failed", "moving", "big"].map(|name| machine(name, "worker-0", true));
    let big = Machine { memory: 1 << 50, ..big };
    let recoveries = [
        saved("rec_0001", &failed, 1_798_400_000, &[Suspected, Fencing], journal::Outcome::Failed),
        saved(
            "rec_0002",
            &moving,
            1_798_400_100,
            &[Suspected, Fencing, Choosing, Retiring, Restoring, Rerouting],
            journal::Outcome::Running,
        ),
    ];
    let made = SystemTime::now();
    let points = [&failed, &moving, &big].map(|of| point(&format!("pnt_{}", of.name), of, made)).to_vec();
    let world = World { machines: vec![failed, moving, big], points, members: two_workers(), ..World::default() };
    let mut setup = setup(world, false, &recoveries);
    let snapshot = read(&mut setup.live).await;
    let [big, failed, moving] = &snapshot.status.machines[..] else { panic!("{:?}", snapshot.status.machines) };

    assert_eq!(
        (big.state, failed.state, moving.state),
        (MachineState::Protected, MachineState::Failed, MachineState::Recovering)
    );
    let warning = big.warning.as_deref().expect("no other worker has room for it");
    assert!(warning.contains("would not come back if worker-0 died") && warning.contains("Next: "), "{warning}");
    let warning = failed.warning.as_deref().expect("its recovery failed");
    assert!(warning.contains("cannot confirm that worker-0 is off") && warning.contains("Next: "), "{warning}");

    let steps: Vec<_> = snapshot.recoveries[0].steps.iter().map(|step| step.step.name()).collect();
    assert_eq!(steps, ["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting"]);
}
