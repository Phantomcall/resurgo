//! Lifeline against the fake cluster. Time is simulated, so minutes pass at once.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use jiff::Timestamp;
use tempfile::TempDir;
use tokio::time::{Instant, sleep};

use crate::cluster::*;
use crate::config::Config;
use crate::engine::{Engine, Request, names, new_recovery, requested};
use crate::fake::{self, Fake, Plan, Trouble};
use crate::journal::{Journal, Outcome, Recovery, Step, StepAt};
use crate::proxy::Proxy;
use crate::recover::{Context, usable};
use crate::status::{State, Status};

type Setting = Arc<Context<Fake, Fake>>;

fn setting(fake: &Fake, dir: &Path) -> Setting {
    setting_with(fake, dir, Duration::from_secs(2), false)
}

fn setting_with(fake: &Fake, dir: &Path, confirm_after: Duration, strict: bool) -> Setting {
    let config = Config {
        snapshot_every: Duration::from_secs(5),
        keep_ready: 3,
        confirm_after,
        dead_after: Duration::from_secs(30),
        silent_after: Duration::from_secs(3),
        watch_port: 9,
        strict,
        proxy: String::new(),
        state_dir: dir.into(),
        status_listen: String::new(),
        power: BTreeMap::new(),
    };
    let journal = Journal::open(dir).unwrap();
    Arc::new(Context {
        cluster: fake.clone(),
        power: fake.clone(),
        proxy: strict.then(|| Box::new(fake.clone()) as Box<dyn Proxy>),
        journal,
        config,
        started: Instant::now(),
        fencing: Default::default(),
        watch: Default::default(),
    })
}

/// Two workers, and the machine `shop` on the first with three ready points and one unfinished.
fn cluster() -> (Fake, String, Vec<String>) {
    let mut state = fake::State::default();
    state.add_worker("w0", 4096);
    state.add_worker("w1", 4096);
    let shop = state.add_machine("shop", "w0");
    let points = (0..3).map(|_| state.add_point(&shop, PointState::Ready)).collect();
    state.add_point(&shop, PointState::Keeping);
    (Fake::new(state), shop, points)
}

/// Runs Lifeline for this much simulated time, or until it is killed.
async fn lifeline(fake: &Fake, dir: &Path, seconds: u64) {
    lifeline_with(setting(fake, dir), fake, seconds).await;
}

async fn lifeline_with(setting: Setting, fake: &Fake, seconds: u64) {
    let engine = Engine::start(setting).unwrap();
    tokio::select! {
        () = engine.run() => unreachable!(),
        () = fake.0.killed.notified() => {}
        () = sleep(Duration::from_secs(seconds)) => {}
    }
}

fn recoveries(dir: &Path) -> Vec<Recovery> {
    Journal::open(dir).unwrap().load().unwrap()
}

fn ask(dir: &Path, id: &str, machine: &str, point: Option<&str>) {
    let request = Request { id: id.into(), machine: machine.into(), point: point.map(Into::into) };
    std::fs::create_dir_all(Request::dir(dir)).unwrap();
    std::fs::write(Request::dir(dir).join(format!("{id}.json")), serde_json::to_vec(&request).unwrap()).unwrap();
}

/// Checks that there is exactly one `shop`, that it runs, that names and ports lead to it, and that there never were
/// two. Answers its worker.
fn whole(fake: &Fake, context: &str) -> String {
    let state = fake.state();
    let [shop] = state.named("shop")[..] else { panic!("{context}: {:?}", state.named("shop")) };
    let worker = shop.worker.clone().unwrap_or_default();
    assert_eq!(shop.phase, Phase::Running, "{context}");
    assert_eq!(state.executing, BTreeMap::from([(shop.id.clone(), worker.clone())]), "{context}");
    assert_eq!(state.routes["port-shop"], shop.id, "{context}");
    assert_eq!(shop.nets[0].names, ["shop"], "{context}");
    assert_eq!((shop.labels["team"].as_str(), shop.tags.len()), ("shop", 1), "{context}");
    assert!(shop.is_protected(), "{context}");
    assert_eq!(state.breaches, [""; 0], "{context}");
    worker
}

/// In memory where that exists: these tests save thousands of times, and none of them cuts this computer's power.
fn state_dir() -> TempDir {
    tempfile::tempdir_in("/dev/shm").or_else(|_| tempfile::tempdir()).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_dead_workers_machine_comes_back_from_its_newest_ready_point() {
    let (fake, old, points) = cluster();
    let dir = state_dir();
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;

    assert_eq!(whole(&fake, ""), "w1");
    assert!(!fake.state().machines.contains_key(&old), "the old record is gone");
    let [recovery] = &recoveries(dir.path())[..] else { panic!("one recovery") };
    assert_eq!(recovery.result, Outcome::Done);
    assert_eq!(recovery.point.as_ref(), points.last());
    let steps: Vec<_> = recovery.steps.iter().map(|step| step.step.name()).collect();
    assert_eq!(steps, ["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting", "done"]);
}

/// What the cluster is like when a recovery starts.
#[derive(Clone, Copy, Debug)]
enum Scene {
    Plain,
    /// The newest point does not start.
    BrokenPoint,
    /// The second worker is cut off with the new copy running, and there is a third.
    SecondWorkerDies,
}

impl Scene {
    /// The cluster, the old machine's id, its points, and a state directory with a recovery that was just decided on.
    fn set(self) -> (Fake, String, Vec<String>, TempDir) {
        let (fake, old, points) = cluster();
        // The old copy runs on behind a cut network, so a power-off that was skipped would show.
        fake.state().seem_dead("w0");
        match self {
            Self::Plain => {}
            Self::BrokenPoint => drop(fake.state().broken_points.insert(points[2].clone())),
            Self::SecondWorkerDies => {
                fake.state().add_worker("w2", 1024);
                fake.state().traps.insert("w1".into());
            }
        }
        let dir = state_dir();
        let context = setting(&fake, dir.path());
        let machine = fake.state().machines[&old].clone();
        context.journal.save(&new_recovery(&context, &machine, Timestamp::now(), None)).unwrap();
        (fake, old, points, dir)
    }
}

/// Runs Lifeline until it is killed, or until some seconds after the recovery has ended. A worker has to stay dead for
/// a short time only: while Lifeline just waits, every moment is like the next.
async fn see_it_through(fake: &Fake, dir: &Path, look_every: Duration, seconds_after: u64) {
    let over = async {
        while recoveries(dir)[0].is_running() {
            sleep(look_every).await;
        }
        sleep(Duration::from_secs(seconds_after)).await;
    };
    let setting = setting_with(fake, dir, Duration::from_millis(500), false);
    tokio::select! {
        () = lifeline_with(setting, fake, 600) => {}
        () = over => {}
    }
}

/// Makes the other threads stop too when one fails.
struct StopAll<'a>(&'a AtomicUsize, usize);

impl Drop for StopAll<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(self.1, Ordering::Relaxed);
        }
    }
}

/// Runs every case, six at a time.
fn each<T: Sync, R: Send>(cases: &[T], run: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let work = || {
        let _stop = StopAll(&next, cases.len());
        let mut results = Vec::new();
        while let Some(case) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
            results.push(run(case));
        }
        results
    };
    std::thread::scope(|scope| {
        let threads: Vec<_> = (0..6).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    })
}

fn simulated<T>(what: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap().block_on(what)
}

/// L9 and Q8: something goes wrong at every single call of a recovery, before or after that call takes effect.
#[test]
fn trouble_at_any_moment_leaves_one_copy() {
    let mut cases = Vec::new();
    for scene in [Scene::Plain, Scene::BrokenPoint, Scene::SecondWorkerDies] {
        let calls = simulated(async {
            let (fake, _, _, dir) = scene.set();
            see_it_through(&fake, dir.path(), Duration::from_millis(50), 0).await;
            fake.calls()
        });
        assert!(calls > 20, "{scene:?} only made {calls} calls");
        for trouble in [Trouble::Kill, Trouble::Outage, Trouble::Return] {
            for after_effect in [false, true] {
                cases.extend((0..calls).map(|at| (scene, Plan { trouble, at, after_effect })));
            }
        }
    }
    let killed_in = each(&cases, |&(scene, plan)| simulated(survive(scene, plan)));
    let killed_in: BTreeSet<Step> = killed_in.into_iter().flatten().collect();
    println!("{} cases", cases.len());
    for step in [Step::Fencing, Step::Choosing, Step::Retiring, Step::Restoring, Step::Rerouting] {
        assert!(killed_in.contains(&step), "never killed in {}", step.name());
    }
}

/// Answers the step that Lifeline was killed in, if it was.
async fn survive(scene: Scene, plan: Plan) -> Option<Step> {
    let (fake, old, points, dir) = scene.set();
    fake.plan(Some(plan));
    // If the worker came back and was cut again, virtax lets the old record go only once it has noticed that.
    see_it_through(&fake, dir.path(), Duration::from_secs(1), 20).await;
    let mut killed_in = None;
    if plan.trouble == Trouble::Kill {
        killed_in = Some(recoveries(dir.path())[0].step());
        fake.plan(None);
        see_it_through(&fake, dir.path(), Duration::from_secs(1), 20).await;
    }

    let context = format!("{scene:?}, {plan:?}");
    let runs_on = whole(&fake, &context);
    if plan.trouble == Trouble::Return && runs_on == "w0" {
        // It was back before its power was cut, so it was left alone.
        let all = recoveries(dir.path());
        assert_eq!((all.len(), all[0].result, all[0].step()), (1, Outcome::Failed, Step::Fencing), "{context}");
        assert!(all[0].may_retry && fake.state().machines.contains_key(&old), "{context}");
        assert_eq!(all[0].called_off, all[0].cuts.is_empty(), "{context}");
        return None;
    }
    let point = if matches!(scene, Scene::BrokenPoint) { &points[1] } else { &points[2] };
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result, all[0].point.as_ref()), (1, Outcome::Done, Some(point)), "{context}");
    let state = fake.state();
    assert!(!state.machines.contains_key(&old), "{context}: the old record is still there");
    assert_eq!(state.copies.len(), 2, "{context}: disks are left behind");
    killed_in
}

/// A request whose answer was lost can still arrive after Lifeline has asked again.
#[tokio::test(start_paused = true)]
async fn a_copy_that_was_made_twice_is_removed() {
    let (fake, _, points, dir) = Scene::Plain.set();
    let copy = |id: &str, phase| {
        let mut machine = fake.state().named("shop")[0].clone();
        machine.labels.insert(RECOVERY.into(), recoveries(dir.path())[0].id.clone());
        Machine { id: id.into(), worker: Some("w1".into()), phase, ..machine }
    };
    let (first, second) = (copy("made_1", Phase::Running), copy("made_2", Phase::Stopped));
    let mut all = recoveries(dir.path());
    all[0].steps.push(StepAt { step: Step::Restoring, at: Timestamp::now() });
    (all[0].to, all[0].point) = (Some("w1".into()), Some(points[2].clone()));
    all[0].ports = fake.ports(&all[0].old.id).await.unwrap();
    Journal::open(dir.path()).unwrap().save(&all[0]).unwrap();
    {
        let mut state = fake.state();
        state.cut_power("w0");
        state.machines = BTreeMap::from([(first.id.clone(), first), (second.id.clone(), second)]);
        state.executing.insert("made_1".into(), "w1".into());
    }
    see_it_through(&fake, dir.path(), Duration::from_secs(1), 6).await;
    whole(&fake, "");
    assert!(fake.state().machines.contains_key("made_1"));
}

/// A second worker gets the same double check as the first before its power is cut.
#[tokio::test(start_paused = true)]
async fn a_blip_of_the_new_worker_costs_nothing() {
    let (fake, _, _, dir) = Scene::SecondWorkerDies.set();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    while !fake.state().traps.is_empty() {
        sleep(Duration::from_millis(10)).await;
    }
    sleep(Duration::from_secs(1)).await;
    fake.state().come_back("w1");
    sleep(Duration::from_secs(30)).await;
    running.abort();
    assert_eq!(whole(&fake, ""), "w1");
    assert!(!fake.state().powered_off.contains("w1"));
}

#[tokio::test(start_paused = true)]
async fn a_recovery_waits_while_every_worker_looks_dead() {
    let (fake, old, points) = cluster();
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    fake.state().traps.insert("w1".into());
    fake.state().cut_power("w0");
    sleep(Duration::from_secs(300)).await;
    assert!(recoveries(dir.path())[0].is_running());
    assert_eq!(fake.state().powered_off, BTreeSet::from(["w0".to_owned()]), "no power is cut blindly");
    fake.state().come_back("w1");
    sleep(Duration::from_secs(30)).await;
    running.abort();
    assert_eq!(whole(&fake, ""), "w1");
    assert!(!fake.state().machines.contains_key(&old) && !points.is_empty());
}

/// The new worker dies when all is moved and only the service has to answer. That is a new failure.
#[tokio::test(start_paused = true)]
async fn a_failure_while_rerouting_starts_a_new_recovery() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    fake.state().add_worker("w2", 1024);
    fake.state().cut_off_when_asked = Some("w1".into());
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 120).await;
    assert_eq!(whole(&fake, ""), "w2");
    let results: Vec<_> = recoveries(dir.path()).iter().map(|one| (one.result, one.to.clone().unwrap())).collect();
    assert_eq!(results, [(Outcome::Failed, "w1".to_owned()), (Outcome::Done, "w2".to_owned())]);
}

#[tokio::test(start_paused = true)]
async fn names_that_could_not_move_are_not_forgotten() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    fake.state().names_cannot_move = true;
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 200).await;
    assert_eq!(recoveries(dir.path())[0].step(), Step::Rerouting);
    fake.state().names_cannot_move = false;
    ask(dir.path(), "r1", "shop", None);
    lifeline(&fake, dir.path(), 60).await;
    whole(&fake, "names and ports");
}

/// There was nothing to restore, so there is nothing to keep either.
#[tokio::test(start_paused = true)]
async fn a_machine_without_points_is_protected_again_when_its_worker_is_back() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    fake.state().points.clear();
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result), (1, Outcome::Failed));
    assert!(all[0].advice().starts_with("start w0 again"), "{}", all[0].advice());
    fake.state().power_on("w0");
    lifeline(&fake, dir.path(), 60).await;
    assert_eq!((whole(&fake, "").as_str(), recoveries(dir.path()).len()), ("w0", 1));
    assert_eq!(fake.state().points.values().filter(|point| point.state == PointState::Ready).count(), 3);
}

#[tokio::test(start_paused = true)]
async fn taking_the_label_off_accepts_the_machine_as_it_is() {
    let (fake, shop, points) = cluster();
    let dir = state_dir();
    fake.state().workers.get_mut("w1").unwrap().open = false;
    fake.state().cut_power("w0");
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(60)).await;
    fake.state().power_on("w0");
    sleep(Duration::from_secs(60)).await;
    let label = |value: &str| {
        fake.state().machines.get_mut(&shop).unwrap().labels.insert(PROTECT.into(), value.into());
    };
    assert_eq!(fake.state().captures, 0, "new points would push out the ones with the memory");
    assert!(points.iter().all(|point| fake.state().points.contains_key(point)));
    label("false");
    sleep(Duration::from_secs(5)).await;
    label("true");
    sleep(Duration::from_secs(20)).await;
    running.abort();
    assert!(fake.state().captures > 0);
    assert_eq!(recoveries(dir.path()).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_request_that_expired_is_not_carried_out() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    ask(dir.path(), "r1", "shop", None);
    let file = std::fs::File::options().write(true).open(Request::dir(dir.path()).join("r1.json")).unwrap();
    file.set_modified(SystemTime::now() - Request::VALID * 2).unwrap();
    lifeline(&fake, dir.path(), 60).await;
    assert!(recoveries(dir.path()).is_empty());
    assert!(fake.state().machines.contains_key(&old));
    assert_eq!(std::fs::read_dir(Request::dir(dir.path())).unwrap().count(), 0);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_restored_without_a_confirmed_power_off() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    lifeline(&fake, dir.path(), 120).await;

    let [recovery] = &recoveries(dir.path())[..] else { panic!("one recovery") };
    assert_eq!((recovery.result, recovery.step()), (Outcome::Failed, Step::Fencing));
    assert!(recovery.reason.as_ref().unwrap().contains("cannot confirm that w0 is off"));
    assert!(!recovery.called_off);
    assert_eq!(fake.state().executing, BTreeMap::from([(old.clone(), "w0".to_owned())]));

    // The worker was only cut off. Once it is back, its machine is protected again.
    fake.state().workers.get_mut("w0").unwrap().alive = true;
    let before = fake.state().captures;
    lifeline(&fake, dir.path(), 20).await;
    assert!(fake.state().captures > before);
    assert_eq!(whole(&fake, ""), "w0");
}

#[tokio::test(start_paused = true)]
async fn an_older_point_is_used_when_the_newest_does_not_start() {
    let (fake, _, points) = cluster();
    let dir = state_dir();
    fake.state().broken_points.insert(points[2].clone());
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    assert_eq!(whole(&fake, ""), "w1");
    let recovery = &recoveries(dir.path())[0];
    assert_eq!((recovery.point.as_ref(), &recovery.tried), (points.get(1), &vec![points[2].clone()]));
}

#[tokio::test(start_paused = true)]
async fn three_broken_points_are_the_end() {
    let (fake, _, points) = cluster();
    let dir = state_dir();
    fake.state().broken_points.extend(points);
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 200).await;
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result, all[0].tried.len()), (1, Outcome::Failed, 3));
    assert!(fake.state().executing.is_empty());
    assert!(fake.state().copies.is_empty(), "no disks are left behind");
}

#[tokio::test(start_paused = true)]
async fn one_machine_without_room_or_points_does_not_stop_the_others() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    {
        let mut state = fake.state();
        let big = state.add_machine("big", "w0");
        state.machines.get_mut(&big).unwrap().memory = 8 << 30;
        state.add_point(&big, PointState::Ready);
        state.add_machine("new", "w0");
        state.cut_power("w0");
    }
    lifeline(&fake, dir.path(), 60).await;
    let all: BTreeMap<_, _> = recoveries(dir.path()).into_iter().map(|one| (one.machine.clone(), one)).collect();
    assert_eq!(all["shop"].result, Outcome::Done);
    assert!(all["big"].reason.as_ref().unwrap().contains("no healthy worker has room"));
    assert!(all["new"].reason.as_ref().unwrap().contains("no ready point"));
    // The records of what could not be restored stay, for a person to look at.
    let state = fake.state();
    assert_eq!((state.named("big").len(), state.named("new").len()), (1, 1));
}

#[tokio::test(start_paused = true)]
async fn a_silent_service_is_an_alert_and_keeps_the_good_points() {
    let (fake, _, points) = cluster();
    let dir = state_dir();
    fake.state().nothing_listens = true;
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 200).await;
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result, all[0].step()), (1, Outcome::Failed, Step::Rerouting));
    assert!(!all[0].called_off);
    assert!(points.iter().all(|point| fake.state().points.contains_key(point)));

    fake.state().nothing_listens = false;
    ask(dir.path(), "r1", "shop", Some(&points[0]));
    lifeline(&fake, dir.path(), 60).await;
    assert_eq!(whole(&fake, "after a restore by hand"), "w1");
    assert_eq!(recoveries(dir.path())[1].point.as_ref(), points.first());
}

#[tokio::test(start_paused = true)]
async fn protection_follows_the_label_and_keeps_three_points() {
    let (fake, shop, old) = cluster();
    let dir = state_dir();
    let label = |value: &str| {
        fake.state().machines.get_mut(&shop).unwrap().labels.insert(PROTECT.into(), value.into());
    };
    let engine = Engine::start(setting(&fake, dir.path())).unwrap();
    let running = tokio::spawn(engine.run());

    label("false");
    sleep(Duration::from_secs(30)).await;
    assert_eq!(fake.state().captures, 0);
    label("true");
    sleep(Duration::from_secs(10)).await;
    assert!(fake.state().captures > 0, "starts within 10 seconds");
    sleep(Duration::from_secs(1000)).await;
    let captures = fake.state().captures;
    assert!((195..=205).contains(&captures), "one every 5 seconds, not {captures}");
    {
        let state = fake.state();
        assert!((3..=4).contains(&state.points.len()), "{:?}", state.points.keys());
        assert_eq!(usable(state.points.values().cloned().collect()).len(), 3);
        assert!(old.iter().all(|point| !state.points.contains_key(point)));
    }
    label("false");
    sleep(Duration::from_secs(2)).await;
    let stopped = fake.state().captures;
    sleep(Duration::from_secs(60)).await;
    assert_eq!(fake.state().captures, stopped);
    running.abort();
}

#[tokio::test(start_paused = true)]
async fn slow_snapshots_never_pile_up() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    fake.state().capture_takes = Duration::from_secs(8);
    lifeline(&fake, dir.path(), 200).await;
    // Eight seconds each on a five second beat: every second beat is skipped.
    let captures = fake.state().captures;
    assert!((18..=21).contains(&captures), "{captures}");
    let keeping = fake.state().points.values().filter(|point| point.state == PointState::Keeping).count();
    assert!(keeping <= 1, "{keeping} at once");
}

#[tokio::test(start_paused = true)]
async fn the_new_copy_is_protected_and_survives_the_next_failure() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    let engine = Engine::start(setting(&fake, dir.path())).unwrap();
    let running = tokio::spawn(engine.run());
    sleep(Duration::from_secs(30)).await;
    fake.state().cut_power("w0");
    sleep(Duration::from_secs(20)).await;
    assert_eq!(whole(&fake, "first"), "w1");
    {
        // The old worker is repaired. Its machine must not come back with it.
        let mut state = fake.state();
        state.workers.get_mut("w0").unwrap().alive = true;
        state.powered_off.remove("w0");
    }
    sleep(Duration::from_secs(20)).await;
    fake.state().cut_power("w1");
    sleep(Duration::from_secs(20)).await;
    assert_eq!(whole(&fake, "second"), "w0");
    running.abort();
    let all = recoveries(dir.path());
    assert_eq!(all.len(), 2);
    assert_ne!(all[0].point, all[1].point, "the second used a point of the new copy");
}

#[tokio::test(start_paused = true)]
async fn a_restore_by_hand_replaces_a_running_machine() {
    let (fake, old, points) = cluster();
    let dir = state_dir();
    // A wrong point must not cost the running copy.
    ask(dir.path(), "r1", "shop", Some("pnt_wrong"));
    lifeline(&fake, dir.path(), 20).await;
    assert_eq!(whole(&fake, "after the wrong point"), "w0");
    assert!(recoveries(dir.path())[0].reason.as_ref().unwrap().contains("no ready point pnt_wrong"));
    assert!(fake.state().machines.contains_key(&old));

    ask(dir.path(), "r2", "nobody", None);
    let newest = usable(fake.state().points.values().cloned().collect())[0].id.clone();
    ask(dir.path(), "r3", "shop", None);
    lifeline(&fake, dir.path(), 60).await;
    let all: BTreeMap<_, _> = recoveries(dir.path()).into_iter().map(|one| (one.request.clone(), one)).collect();
    assert!(all[&Some("r2".to_owned())].reason.as_ref().unwrap().contains("no protected machine is called nobody"));
    assert_eq!(all[&Some("r3".to_owned())].result, Outcome::Done);
    assert_eq!(all[&Some("r3".to_owned())].point.as_ref(), Some(&newest));
    assert!(!fake.state().machines.contains_key(&old));
    assert!(!points.is_empty() && fake.state().powered_off.is_empty(), "no power was cut");
    assert_eq!(std::fs::read_dir(Request::dir(dir.path())).unwrap().count(), 0);
    whole(&fake, "after the restore");
}

/// The worker looks alive when it is asked to stop the machine, but the order never arrives.
#[tokio::test(start_paused = true)]
async fn a_restore_by_hand_does_not_trust_a_worker_that_then_goes_silent() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    let context = setting(&fake, dir.path());
    let request = Request { id: "r1".into(), machine: "shop".into(), point: None };
    let machines: Vec<_> = fake.state().machines.values().cloned().collect();
    let recovery = requested(&context, &request, &machines, None);
    context.journal.save(&recovery).unwrap();
    let running = tokio::spawn(crate::recover::run(context, recovery));
    sleep(Duration::from_secs(5)).await;
    {
        let mut state = fake.state();
        state.executing.insert(old, "w0".into());
        state.seem_dead("w0");
    }
    assert_eq!(running.await.unwrap().result, Outcome::Done);
    assert!(fake.state().powered_off.contains("w0"));
    assert_eq!(whole(&fake, ""), "w1");
}

#[tokio::test(start_paused = true)]
async fn two_machines_with_one_name_are_not_protected() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    fake.state().add_machine("shop", "w1");
    lifeline(&fake, dir.path(), 30).await;
    assert_eq!(fake.state().captures, 0);
}

/// Two workers and `shop` with no points yet, behind the strict proxy.
fn strict_cluster() -> Fake {
    let (fake, ..) = cluster();
    fake.state().points.clear();
    fake.state().capture_takes = Duration::from_millis(100);
    fake
}

/// Runs Lifeline in strict mode while a client writes every 50 ms. Answers the next write's number.
async fn strictly(fake: &Fake, dir: &Path, first: u32, time: Duration) -> u32 {
    let mut next = first;
    let client = async {
        loop {
            fake.state().write(next);
            next += 1;
            sleep(Duration::from_millis(50)).await;
        }
    };
    let mut setting = setting_with(fake, dir, Duration::from_secs(2), true);
    // As if it had been running for a while, so that it acts on a dead worker without waiting first.
    Arc::get_mut(&mut setting).unwrap().started -= Duration::from_secs(20);
    let engine = Engine::start(setting).unwrap();
    tokio::select! {
        () = client => {}
        () = engine.run() => {}
        () = fake.0.killed.notified() => {}
        () = sleep(time) => {}
    }
    next
}

/// Promise 5: every write whose reply went out is in the copy that runs now.
fn no_confirmed_write_is_lost(fake: &Fake, context: &str) {
    let state = fake.state();
    let has = &state.writes[&state.named("shop")[0].id];
    let lost: Vec<_> = state.confirmed.difference(has).collect();
    assert!(lost.is_empty(), "{context}: {} confirmed writes are lost, such as {}", lost.len(), lost[0]);
}

/// L10: power is cut at every moment of a snapshot, and Lifeline is killed at every call around that.
#[test]
fn strict_mode_loses_no_confirmed_write() {
    let kill = |at, after_effect| Some(Plan { trouble: Trouble::Kill, at, after_effect });
    let mut cases: Vec<_> = (0..200).step_by(3).map(|cut_ms| (cut_ms, None, None)).collect();
    let calls = each(&cases, |&(cut_ms, ..)| simulated(survive_strictly(cut_ms, None, None)));
    let calls = calls.into_iter().max().unwrap();
    assert!(calls > 50, "only {calls} calls");
    for after_effect in [false, true] {
        cases.extend((0..24).map(|at| (400, kill(at, after_effect), None)));
        cases.extend((0..calls).map(|at| (at as u64 * 7 % 200, None, kill(at, after_effect))));
    }
    each(&cases, |&(cut_ms, before, after)| simulated(survive_strictly(cut_ms, before, after)));
    println!("{} cases, {calls} calls", cases.len());
}

/// `before` and `after` say when Lifeline is killed: at a call before the power cut, or at one after it. Answers how
/// many calls there were from the cut until snapshots were running again.
async fn survive_strictly(cut_ms: u64, before: Option<Plan>, after: Option<Plan>) -> usize {
    let context = format!("cut after {cut_ms} ms, {before:?}, {after:?}");
    let (fake, dir) = (strict_cluster(), state_dir());
    let mut next = strictly(&fake, dir.path(), 0, Duration::from_secs(1)).await;
    assert!(!fake.state().confirmed.is_empty(), "{context}");
    fake.plan(before);
    next = strictly(&fake, dir.path(), next, Duration::from_millis(cut_ms)).await;
    fake.state().cut_power("w0");
    fake.plan(after);
    next = strictly(&fake, dir.path(), next, Duration::from_secs(4)).await;
    let calls = fake.calls();
    fake.plan(None);
    let end = strictly(&fake, dir.path(), next, Duration::from_secs(5)).await;

    assert_eq!(whole(&fake, &context), "w1");
    no_confirmed_write_is_lost(&fake, &context);
    let newest = fake.state().confirmed.last().copied().unwrap_or_default();
    assert!(newest + 20 > end, "{context}: no reply went out after write {newest} of {end}");
    calls
}

/// L10: snapshots go on without the proxy, but no reply does. A reply that waits starts a snapshot at once.
#[tokio::test(start_paused = true)]
async fn without_the_strict_proxys_answer_no_reply_goes_out() {
    let (fake, dir) = (strict_cluster(), state_dir());
    fake.state().proxy_is_silent = true;
    let next = strictly(&fake, dir.path(), 0, Duration::from_secs(60)).await;
    assert!((11..=14).contains(&fake.state().captures), "{} snapshots", fake.state().captures);
    assert!(fake.state().confirmed.is_empty() && !fake.state().held.is_empty());

    fake.state().proxy_is_silent = false;
    let next = strictly(&fake, dir.path(), next, Duration::from_secs(10)).await;
    let newest = *fake.state().confirmed.last().unwrap();
    assert!(newest + 10 > next, "the last reply that went out is {} ms old", (next - newest) * 50);
}

/// The proxy marks replies as covered while the snapshot is already being taken. They are not in it.
#[test]
fn a_proxy_that_hears_too_late_releases_nothing() {
    let cases: Vec<u64> = (0..60).map(|n| n * 40).collect();
    each(&cases, |&cut_ms| {
        simulated(async {
            let (fake, dir) = (strict_cluster(), state_dir());
            fake.state().proxy_is_late = true;
            let next = strictly(&fake, dir.path(), 0, Duration::from_millis(11_000 + cut_ms)).await;
            fake.state().cut_power("w0");
            strictly(&fake, dir.path(), next, Duration::from_secs(5)).await;
            whole(&fake, "");
            no_confirmed_write_is_lost(&fake, &format!("cut after {cut_ms} ms"));
        });
    });
}

#[tokio::test(start_paused = true)]
async fn strict_mode_never_goes_back_behind_a_reply() {
    let (fake, dir) = (strict_cluster(), state_dir());
    strictly(&fake, dir.path(), 0, Duration::from_secs(20)).await;
    let points = usable(fake.state().points.values().cloned().collect());
    fake.state().broken_points.insert(points[0].id.clone());
    fake.state().cut_power("w0");
    strictly(&fake, dir.path(), 9000, Duration::from_secs(120)).await;
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result), (1, Outcome::Failed));
    assert!(all[0].reason.as_ref().unwrap().contains("lacks confirmed writes"), "{:?}", all[0].reason);
    assert!(fake.state().executing.is_empty());

    ask(dir.path(), "r1", "shop", Some(&points[1].id));
    strictly(&fake, dir.path(), 9000, Duration::from_secs(30)).await;
    assert!(recoveries(dir.path())[1].reason.as_ref().unwrap().contains("set strict = false"));
    ask(dir.path(), "r2", "shop", Some(&points[1].id));
    lifeline(&fake, dir.path(), 60).await;
    assert_eq!(whole(&fake, "a person accepted the loss"), "w1");
}

/// Lifeline is killed around the moment replies go out, and then the newest point does not start.
#[test]
fn no_crash_hides_that_replies_went_out() {
    let cases: Vec<_> = (0..48).map(|n| (n / 2, n % 2 == 0)).collect();
    let restored = each(&cases, |&(at, after_effect)| {
        simulated(async {
            let (fake, dir) = (strict_cluster(), state_dir());
            strictly(&fake, dir.path(), 0, Duration::from_secs(1)).await;
            fake.plan(Some(Plan { trouble: Trouble::Kill, at, after_effect }));
            strictly(&fake, dir.path(), 1000, Duration::from_secs(5)).await;
            fake.plan(None);
            let points = usable(fake.state().points.values().cloned().collect());
            fake.state().broken_points.insert(points[0].id.clone());
            fake.state().cut_power("w0");
            strictly(&fake, dir.path(), 2000, Duration::from_secs(100)).await;
            if fake.state().executing.is_empty() {
                return false;
            }
            no_confirmed_write_is_lost(&fake, &format!("killed at call {at}, {after_effect}"));
            true
        })
    });
    // An older point is fine as long as no reply went out after it.
    assert!(restored.contains(&true) && restored.contains(&false), "{restored:?}");
}

/// On 30 December, the old record and the new copy of one machine raised the alarm about two machines in strict mode.
#[test]
fn the_old_record_of_a_machine_is_not_a_second_machine() {
    let fake = Fake::new(fake::State::default());
    let [shop, again, cart] = ["shop", "shop", "cart"].map(|name| fake.state().add_machine(name, "w0"));
    let machines: Vec<_> = [shop, again, cart].iter().map(|id| fake.state().machines[id].clone()).collect();
    let machines: Vec<_> = machines.iter().collect();
    assert_eq!(names(&machines[..2], |name| name == "shop"), ["shop"]);
    assert_eq!(names(&machines[..2], |_| false), ["shop", "shop"], "without a recovery, they are two");
    assert_eq!(names(&machines, |name| name == "shop"), ["cart", "shop"]);
}

/// The proxy cannot tell whose snapshot covers a reply.
#[tokio::test(start_paused = true)]
async fn strict_mode_covers_one_machine_only() {
    let (fake, dir) = (strict_cluster(), state_dir());
    fake.state().add_machine("other", "w1");
    let next = strictly(&fake, dir.path(), 0, Duration::from_secs(30)).await;
    assert!(fake.state().confirmed.is_empty());
    assert!(fake.state().captures >= 10);
    let id = fake.state().named("other")[0].id.clone();
    fake.state().machines.get_mut(&id).unwrap().labels.clear();
    strictly(&fake, dir.path(), next, Duration::from_secs(10)).await;
    assert!(!fake.state().confirmed.is_empty());
}

/// The label was taken off a restored machine, and someone then restores it by name.
#[tokio::test(start_paused = true)]
async fn probe_restore_after_label_removed() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    assert_eq!(whole(&fake, "after the recovery"), "w1");
    fake.state().power_on("w0");
    let id = fake.state().named("shop")[0].id.clone();
    fake.state().machines.get_mut(&id).unwrap().labels.remove(PROTECT);
    ask(dir.path(), "r1", "shop", None);
    lifeline(&fake, dir.path(), 60).await;
    let state = fake.state();
    assert!(
        state.breaches.is_empty() && state.executing.len() == 1,
        "{} copies run, {:?}",
        state.executing.len(),
        state.breaches.first()
    );
}

/// Fencing failed, someone force-stops the record, then restores by hand.
#[tokio::test(start_paused = true)]
async fn probe_restore_after_forced_stop() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    lifeline(&fake, dir.path(), 120).await;
    assert_eq!(recoveries(dir.path())[0].result, Outcome::Failed);
    fake.force_stop(&old).await.unwrap();
    ask(dir.path(), "r1", "shop", None);
    lifeline(&fake, dir.path(), 90).await;
    let state = fake.state();
    assert!(
        state.breaches.is_empty() && state.executing.len() == 1,
        "{} copies run, {:?}",
        state.executing.len(),
        state.breaches.first()
    );
}

/// The state directory is new, and another machine still carries the label of the old rec_0001.
#[tokio::test(start_paused = true)]
async fn probe_recovery_ids_repeat() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    let billing = fake.state().add_machine("billing", "w1");
    fake.state().machines.get_mut(&billing).unwrap().labels.insert(RECOVERY.into(), "rec_0001".into());
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    let result = recoveries(dir.path())[0].result;
    let state = fake.state();
    assert!(
        state.named("shop").iter().any(|m| state.executing.contains_key(&m.id))
            && state.executing.contains_key(&billing),
        "recovery says {result:?}, shop records: {}, shop's port leads to {}, billing is {billing}",
        state.named("shop").len(),
        state.routes["port-shop"]
    );
}

/// Lifeline died while fencing. The worker is long back and healthy when Lifeline starts again.
#[tokio::test(start_paused = true)]
async fn probe_restart_cuts_a_healthy_worker() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    let context = setting(&fake, dir.path());
    let machine = fake.state().machines[&old].clone();
    let mut recovery = new_recovery(&context, &machine, Timestamp::now(), None);
    recovery.steps.push(StepAt { step: Step::Fencing, at: Timestamp::now() });
    context.journal.save(&recovery).unwrap();
    drop(context);
    assert!(fake.state().workers["w0"].alive);
    lifeline(&fake, dir.path(), 60).await;
    assert!(!fake.state().powered_off.contains("w0"), "the healthy worker w0 was powered off");
}

/// Fencing failed, and a person stops the record by force, or even removes it. The old copy runs on, cut off.
async fn stopped_only_on_paper(removed: bool) -> (Fake, TempDir) {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    lifeline(&fake, dir.path(), 120).await;
    fake.force_stop(&old).await.unwrap();
    if removed {
        fake.state().machines.remove(&old);
    }
    (fake, dir)
}

#[tokio::test(start_paused = true)]
async fn a_restore_by_hand_waits_for_the_power_of_a_machine_stopped_on_paper() {
    for removed in [false, true] {
        let (fake, dir) = stopped_only_on_paper(removed).await;
        // A typo in between must not make Lifeline forget where the old copy is.
        ask(dir.path(), "r1", "shop", Some("pnt_typo"));
        lifeline(&fake, dir.path(), 60).await;
        ask(dir.path(), "r2", "shop", None);
        lifeline(&fake, dir.path(), 120).await;
        let all = recoveries(dir.path());
        assert!(all[2].reason.as_ref().unwrap().contains("cannot confirm that w0 is off"), "{:?}", all[2].reason);
        assert_eq!(fake.state().executing.len(), 1, "removed: {removed}");

        fake.state().power_is_broken = false;
        fake.state().breaches.clear();
        ask(dir.path(), "r3", "shop", None);
        lifeline(&fake, dir.path(), 90).await;
        assert_eq!(recoveries(dir.path())[3].result, Outcome::Done);
        let state = fake.state();
        assert!(state.powered_off.contains("w0"));
        assert_eq!(state.executing.values().collect::<Vec<_>>(), ["w1"], "removed: {removed}");
        assert_eq!(state.routes["port-shop"], state.named("shop")[0].id, "removed: {removed}");
    }
}

/// Lifeline is killed, or virtax is away, during such a restore: at every fourth call while it only waits to be sure of
/// the workers, and at every single one after that.
#[test]
fn trouble_during_a_restore_by_hand_leaves_one_copy() {
    let ready = || async {
        let (fake, dir) = stopped_only_on_paper(false).await;
        fake.state().power_is_broken = false;
        ask(dir.path(), "r1", "shop", None);
        fake.plan(None);
        (fake, dir)
    };
    let (fenced, calls) = simulated(async {
        let (fake, dir) = ready().await;
        let mut fenced = 0;
        let watch = async {
            while recoveries(dir.path()).get(1).is_none_or(Recovery::is_running) {
                if recoveries(dir.path()).get(1).is_none_or(|one| one.step() == Step::Fencing) {
                    fenced = fake.calls();
                }
                sleep(Duration::from_millis(20)).await;
            }
        };
        tokio::select! {
            () = watch => {}
            () = lifeline(&fake, dir.path(), 200) => panic!("it takes too long"),
        }
        (fenced, fake.calls())
    });
    let moments: Vec<_> = (0..fenced.saturating_sub(12)).step_by(4).chain(fenced.saturating_sub(12)..calls).collect();
    let mut cases = Vec::new();
    for trouble in [Trouble::Kill, Trouble::Outage] {
        for after_effect in [false, true] {
            cases.extend(moments.iter().map(|&at| Plan { trouble, at, after_effect }));
        }
    }
    let killed_in = each(&cases, |&plan| {
        simulated(async {
            let (fake, dir) = ready().await;
            fake.plan(Some(plan));
            lifeline(&fake, dir.path(), 150).await;
            let step = recoveries(dir.path()).get(1).map(Recovery::step);
            fake.plan(None);
            lifeline(&fake, dir.path(), 60).await;
            assert_eq!(whole(&fake, &format!("{plan:?}")), "w1");
            step.filter(|_| plan.trouble == Trouble::Kill)
        })
    });
    println!("{} cases, {fenced} of {calls} calls while fencing", cases.len());
    let killed_in: BTreeSet<_> = killed_in.into_iter().flatten().collect();
    for step in [Step::Fencing, Step::Choosing, Step::Retiring, Step::Restoring, Step::Rerouting] {
        assert!(killed_in.contains(&step), "never killed in {}", step.name());
    }
}

/// The restored copy was stopped by force while its worker was cut off, and the last recovery was a success.
#[tokio::test(start_paused = true)]
async fn a_restored_copy_that_is_stopped_on_paper_is_not_doubled() {
    for removed in [false, true] {
        let (fake, ..) = cluster();
        let dir = state_dir();
        fake.state().cut_power("w0");
        lifeline(&fake, dir.path(), 60).await;
        fake.state().power_on("w0");
        fake.state().seem_dead("w1");
        let id = fake.state().named("shop")[0].id.clone();
        fake.force_stop(&id).await.unwrap();
        if removed {
            fake.state().machines.remove(&id);
        }
        ask(dir.path(), "r1", "shop", None);
        lifeline(&fake, dir.path(), 90).await;
        let state = fake.state();
        assert!(state.powered_off.contains("w1"), "removed: {removed}");
        assert_eq!(state.executing.values().collect::<Vec<_>>(), ["w0"], "removed: {removed}");
        assert_eq!(state.routes["port-shop"], state.named("shop")[0].id, "removed: {removed}");
    }
}

/// Lifeline never recovered this machine, so it does not know where it last ran.
#[tokio::test(start_paused = true)]
async fn a_stopped_machine_is_only_restored_when_it_can_run_nowhere() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    fake.state().seem_dead("w0");
    fake.force_stop(&old).await.unwrap();
    ask(dir.path(), "r1", "shop", None);
    lifeline(&fake, dir.path(), 60).await;
    let why = recoveries(dir.path())[0].reason.clone().unwrap();
    assert!(why.contains("may still run on w0"), "{why}");
    assert!(fake.state().powered_off.is_empty(), "w0 may have nothing to do with it");
    assert_eq!(fake.state().executing.len(), 1);

    // With the network back, virtax stops it there.
    fake.state().come_back("w0");
    fake.state().executing.clear();
    fake.state().machines.get_mut(&old).unwrap().phase = Phase::Stopped;
    ask(dir.path(), "r2", "shop", None);
    lifeline(&fake, dir.path(), 60).await;
    whole(&fake, "after the restore");
}

/// Another machine that is not protected has the name, or the last copy was renamed. Neither may be touched.
#[tokio::test(start_paused = true)]
async fn a_restore_by_hand_is_refused_when_the_name_is_not_clear() {
    for renamed in [false, true] {
        let (fake, ..) = cluster();
        let dir = state_dir();
        fake.state().cut_power("w0");
        lifeline(&fake, dir.path(), 60).await;
        fake.state().power_on("w0");
        let id = fake.state().named("shop")[0].id.clone();
        let id = if renamed {
            fake.state().machines.get_mut(&id).unwrap().name = "old-shop".into();
            id
        } else {
            let mut state = fake.state();
            state.machines.remove(&id);
            state.executing.clear();
            let other = state.add_machine("shop", "w0");
            state.machines.get_mut(&other).unwrap().labels.clear();
            other
        };
        // Asking again changes nothing: a refusal is not mistaken for the last recovery.
        for request in ["r1", "r2"] {
            ask(dir.path(), request, "shop", None);
            lifeline(&fake, dir.path(), 40).await;
        }
        let all = recoveries(dir.path());
        assert_eq!(all.len(), 3);
        let expected = if renamed { "is now called \"old-shop\"" } else { "is not protected" };
        for refused in &all[1..] {
            assert!(
                refused.refused && !refused.called_off && refused.reason.as_ref().unwrap().contains(expected),
                "{:?}",
                refused.reason
            );
        }
        assert_eq!(fake.state().executing.keys().collect::<Vec<_>>(), [&id], "renamed: {renamed}");
    }
}

/// The name decides too, should two recoveries ever share an id.
#[tokio::test(start_paused = true)]
async fn a_recovery_takes_no_machine_with_another_name_for_its_own() {
    let (fake, _, _, dir) = Scene::Plain.set();
    let billing = fake.state().add_machine("billing", "w1");
    let id = recoveries(dir.path())[0].id.clone();
    fake.state().machines.get_mut(&billing).unwrap().labels.insert(RECOVERY.into(), id);
    lifeline(&fake, dir.path(), 60).await;
    let state = fake.state();
    assert!(state.executing.contains_key(&billing) && state.executing.contains_key(&state.named("shop")[0].id));
    assert_ne!(state.routes["port-shop"], billing);
}

#[test]
fn recovery_ids_only_go_up() {
    let (one, two) = (state_dir(), state_dir());
    let journal = Journal::open(one.path()).unwrap();
    let ids: BTreeSet<_> = (0..1000).map(|_| journal.new_id()).collect();
    assert_eq!(ids.len(), 1000);
    // A new directory carries on from the clock, not from 1.
    let clock = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_millis();
    let first: u128 = Journal::open(two.path()).unwrap().new_id()["rec_".len()..].parse().unwrap();
    assert!(first + 60_000 > clock, "{first} is not the time");
    // As if the clock had been set back since this one was saved.
    let (fake, old, _) = cluster();
    let machine = fake.state().machines[&old].clone();
    let mut future = simulated(async { new_recovery(&setting(&fake, two.path()), &machine, Timestamp::now(), None) });
    future.id = "rec_9000000000000".into();
    journal.save(&future).unwrap();
    assert_eq!(Journal::open(one.path()).unwrap().new_id(), "rec_9000000000001");
}

/// The power control fails at first. By the time it works, the worker is back and healthy.
#[tokio::test(start_paused = true)]
async fn a_worker_that_is_back_before_its_power_is_cut_keeps_it() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    sleep(Duration::from_secs(10)).await;
    assert_eq!(recoveries(dir.path())[0].step(), Step::Fencing);
    fake.state().come_back("w0");
    fake.state().power_is_broken = false;
    let before = fake.state().captures;
    sleep(Duration::from_secs(20)).await;
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result), (1, Outcome::Failed));
    assert!(all[0].reason.as_ref().unwrap().contains("w0 is alive again"), "{:?}", all[0].reason);
    // Its power control was asked, and failed. That does not prove that the power stayed on.
    assert!(!all[0].called_off && all[0].may_retry && !all[0].refused && all[0].cuts.contains_key("w0"));
    assert!(fake.state().powered_off.is_empty() && fake.state().captures > before, "it is protected again");
    assert_eq!(fake.state().named("shop")[0].id, old);

    // The next failure is recovered as usual.
    fake.state().cut_power("w0");
    sleep(Duration::from_secs(30)).await;
    running.abort();
    assert_eq!(whole(&fake, ""), "w1");
    let all = recoveries(dir.path());
    assert!(all.len() == 2 && all[1].result == Outcome::Done && !all[1].called_off);
}

/// A state directory from before `called_off` and the other later fields still opens.
#[tokio::test(start_paused = true)]
async fn records_of_an_earlier_lifeline_can_be_read() {
    let (_, _, _, dir) = Scene::Plain.set();
    let id = recoveries(dir.path())[0].id.clone();
    let file = dir.path().join("recoveries").join(format!("{id}.json"));
    let mut record: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for field in ["ids", "retired", "refused", "after_failure", "called_off", "cuts"] {
        assert!(record.as_object_mut().unwrap().remove(field).is_some(), "{field}");
    }
    std::fs::write(&file, record.to_string()).unwrap();
    let old = &recoveries(dir.path())[0];
    assert!(old.id == id && !old.called_off && !old.refused);
}

/// Lifeline starts again together with the control server, which has not heard from the healthy worker yet.
#[tokio::test(start_paused = true)]
async fn a_worker_that_has_not_reported_yet_keeps_its_power_after_a_restart() {
    // The recovery that is carried on was decided on before.
    let (fake, old, _, dir) = Scene::Plain.set();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(8)).await;
    fake.state().come_back("w0");
    sleep(Duration::from_secs(30)).await;
    running.abort();
    assert!(fake.state().powered_off.is_empty());
    assert_eq!((whole(&fake, "").as_str(), &fake.state().named("shop")[0].id), ("w0", &old));
    let [one] = &recoveries(dir.path())[..] else { panic!("one recovery") };
    assert!(one.called_off && one.may_retry && !one.refused && one.cuts.is_empty());
    // The control room looks for the first words, and a person has to know the rest.
    let why = one.reason.as_ref().unwrap();
    assert!(why.contains("w0 is alive again, so its power was not cut") && why.contains("without its memory"), "{why}");
}

/// The worker really loses power while its power control does not answer, and boots again by itself. Its machine then
/// starts from the beginning.
#[tokio::test(start_paused = true)]
async fn a_worker_that_restarted_is_not_a_false_alarm() {
    let (fake, shop, _) = cluster();
    let first_boot = fake.state().boots[&shop];
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    fake.state().power_is_broken = true;
    fake.state().cut_power("w0");
    sleep(Duration::from_secs(12)).await;
    fake.state().power_on("w0");
    fake.state().power_is_broken = false;
    sleep(Duration::from_secs(40)).await;
    running.abort();
    let one = &recoveries(dir.path())[0];
    assert!(one.result == Outcome::Failed && !one.called_off, "{:?}", one.reason);
    // The next snapshot shows that the memory is gone, so the good ones stay.
    assert!(recoveries(dir.path())[1].restarted && good_points(&fake, first_boot) > 0);
}

/// Lifeline is killed after it cut the power, and the worker is switched on before Lifeline starts again. Only one of
/// the two recoveries asked for the cut, but neither may deny it.
#[test]
fn a_cut_is_not_denied_after_lifeline_was_killed() {
    let plans: Vec<_> = (100..220)
        .flat_map(|at| [false, true].map(|after_effect| Plan { trouble: Trouble::Kill, at, after_effect }))
        .collect();
    let left_alone = each(&plans, |&plan| {
        simulated(async {
            let (fake, _, _, dir) = Scene::Plain.set();
            let mail = fake.state().add_machine("mail", "w0");
            fake.state().add_point(&mail, PointState::Ready);
            let context = setting(&fake, dir.path());
            let machine = fake.state().machines[&mail].clone();
            context.journal.save(&new_recovery(&context, &machine, Timestamp::now(), None)).unwrap();
            fake.plan(Some(plan));
            see_it_through(&fake, dir.path(), Duration::from_secs(1), 6).await;
            fake.plan(None);
            if !fake.state().lifeline_cut("w0") {
                return [0, 0];
            }
            fake.state().power_on("w0");
            see_it_through(&fake, dir.path(), Duration::from_secs(1), 20).await;
            let all = recoveries(dir.path());
            assert!(all.iter().all(|one| !one.called_off), "{plan:?}: {all:#?}");
            // Which of them ended because the worker was back: those that asked for the cut, and those that did not.
            let ended = |asked: bool| {
                let back = |one: &&Recovery| one.result == Outcome::Failed && one.step() == Step::Fencing;
                all.iter().filter(back).filter(|one| one.cuts.contains_key("w0") == asked).count()
            };
            [ended(true), ended(false)]
        })
    });
    let count = |n: usize| left_alone.iter().map(|one| one[n]).sum::<usize>();
    assert!(count(0) > 0 && count(1) > 0, "both kinds were tried: {}, {}", count(0), count(1));
}

/// A mistyped restore after a failed recovery must not let the good points go.
#[tokio::test(start_paused = true)]
async fn probe_typo_costs_the_good_points() {
    let (fake, _, points) = cluster();
    let dir = state_dir();
    fake.state().nothing_listens = true;
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 200).await;
    assert!(points.iter().all(|point| fake.state().points.contains_key(point)), "kept so far");
    ask(dir.path(), "r1", "shop", Some("pnt_typo"));
    lifeline(&fake, dir.path(), 60).await;
    let left = points.iter().filter(|point| fake.state().points.contains_key(*point)).count();
    assert_eq!(left, points.len(), "good points left");
}

/// As the existing test, but with virtax's default dead_after of 30 s: the cut-off worker looks alive for longer.
#[tokio::test(start_paused = true)]
async fn probe_dead_after_30() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    let context = setting(&fake, dir.path());
    let request = Request { id: "r1".into(), machine: "shop".into(), point: None };
    let machines: Vec<_> = fake.state().machines.values().cloned().collect();
    let recovery = requested(&context, &request, &machines, None);
    context.journal.save(&recovery).unwrap();
    let running = tokio::spawn(crate::recover::run(context, recovery));
    sleep(Duration::from_secs(5)).await;
    fake.state().executing.insert(old, "w0".into());
    sleep(Duration::from_secs(25)).await;
    fake.state().seem_dead("w0");
    let _ = running.await;
    let state = fake.state();
    assert!(state.breaches.is_empty(), "{:?}", state.breaches.first());
}

/// Two dead workers. The power control of one is broken. How long does the other's machine wait?
#[tokio::test(start_paused = true)]
async fn probe_one_broken_power_control_delays_all() {
    let mut state = fake::State::default();
    for name in ["w0", "w1"] {
        state.add_worker(name, 4096);
    }
    for n in 0..4 {
        let id = state.add_machine(&format!("m{n}"), "w0");
        state.add_point(&id, PointState::Ready);
    }
    let fake = Fake::new(state);
    let dir = state_dir();
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    let from = Instant::now();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    while recoveries(dir.path()).len() < 4 || recoveries(dir.path()).iter().any(Recovery::is_running) {
        sleep(Duration::from_secs(1)).await;
    }
    running.abort();
    assert!(
        from.elapsed() < Duration::from_secs(60),
        "four machines of one worker took {} s to give up",
        from.elapsed().as_secs()
    );
}

/// Strict mode must not confirm writes of a service that is not being snapshotted.
#[tokio::test(start_paused = true)]
async fn probe_strict_with_a_double_name() {
    let fake = strict_cluster();
    let dir = state_dir();
    fake.state().add_machine("other", "w1");
    let double = fake.state().add_machine("shop2", "w1");
    fake.state().machines.get_mut(&double).unwrap().name = "shop".into();
    strictly(&fake, dir.path(), 0, Duration::from_secs(40)).await;
    let state = fake.state();
    let covered = state.points.values().filter(|point| point.machine == "shop").count();
    assert!(state.confirmed.is_empty(), "{} writes confirmed, {covered} snapshots of shop", state.confirmed.len());
}

/// A new machine that only shares the name of a deleted one.
#[tokio::test(start_paused = true)]
async fn probe_points_of_a_deleted_machine() {
    let (fake, old, _) = cluster();
    let dir = state_dir();
    let new = {
        let mut state = fake.state();
        state.machines.remove(&old);
        state.executing.remove(&old);
        state.add_machine("shop", "w0")
    };
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    let one = &recoveries(dir.path())[0];
    let of = one.point.as_ref().map(|point| fake.state().points[point].of.clone());
    assert!(
        of.as_ref().is_none_or(|of| *of == new),
        "{:?}: {new} was restored from a point of the deleted {of:?}",
        one.result
    );
}

/// Lifeline is killed at every call around a restore with a typo, after a recovery that failed.
#[test]
fn a_refused_restore_changes_nothing_even_when_lifeline_is_killed() {
    let cases: Vec<_> = (0..40).map(|n| (n / 2, n % 2 == 0)).collect();
    each(&cases, |&(at, after_effect)| {
        simulated(async {
            let (fake, _, points) = cluster();
            let dir = state_dir();
            fake.state().nothing_listens = true;
            fake.state().cut_power("w0");
            lifeline(&fake, dir.path(), 200).await;
            ask(dir.path(), "r1", "shop", Some("pnt_typo"));
            fake.plan(Some(Plan { trouble: Trouble::Kill, at, after_effect }));
            lifeline(&fake, dir.path(), 30).await;
            fake.plan(None);
            lifeline(&fake, dir.path(), 60).await;
            let state = fake.state();
            assert!(points.iter().all(|point| state.points.contains_key(point)), "killed at {at}, {after_effect}");
            let all = recoveries(dir.path());
            assert!(all.len() == 2 && all[1].refused, "killed at {at}, {after_effect}");
        });
    });
}

/// The good points also stay when the restore gets further, and then the old copy cannot be stopped for sure.
#[tokio::test(start_paused = true)]
async fn a_restore_that_cannot_stop_the_old_copy_keeps_the_good_points() {
    let (fake, _, points) = cluster();
    let dir = state_dir();
    fake.state().nothing_listens = true;
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 200).await;
    fake.state().power_on("w0");
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w1");
    ask(dir.path(), "r1", "shop", None);
    lifeline(&fake, dir.path(), 120).await;
    let all = recoveries(dir.path());
    assert!(all.len() == 2 && all[1].reason.as_ref().unwrap().contains("cannot confirm that w1 is off"));
    fake.state().come_back("w1");
    lifeline(&fake, dir.path(), 60).await;
    assert!(points.iter().all(|point| fake.state().points.contains_key(point)));
}

#[tokio::test(start_paused = true)]
async fn a_deleted_machines_point_is_used_only_when_it_is_named() {
    let (fake, old, points) = cluster();
    let dir = state_dir();
    let new = {
        let mut state = fake.state();
        state.machines.remove(&old);
        state.executing.remove(&old);
        state.add_machine("shop", "w0")
    };
    ask(dir.path(), "r1", "shop", None);
    fake.state().capture_takes = Duration::from_secs(1000);
    lifeline(&fake, dir.path(), 60).await;
    let reason = recoveries(dir.path())[0].reason.clone().unwrap();
    assert!(
        reason.contains("3 are of a deleted machine") && reason.contains("resurgo restore shop --point"),
        "{reason}"
    );
    assert!(fake.state().executing.contains_key(&new));
    ask(dir.path(), "r2", "shop", Some(&points[1]));
    lifeline(&fake, dir.path(), 90).await;
    whole(&fake, "from the named point");
    assert_eq!(recoveries(dir.path())[1].point.as_ref(), Some(&points[1]));
}

/// A restored copy has no points of its own yet when its worker dies too. Those of the copy before are the same machine,
/// also for a Lifeline with a new state directory.
#[tokio::test(start_paused = true)]
async fn a_restored_copy_still_owns_the_points_of_the_one_before() {
    for forgets in [false, true] {
        let (fake, _, points) = cluster();
        let (first, second) = (state_dir(), state_dir());
        fake.state().add_worker("w2", 1024);
        fake.state().capture_takes = Duration::from_secs(1000);
        fake.state().cut_power("w0");
        lifeline(&fake, first.path(), 30).await;
        assert_eq!(whole(&fake, "first"), "w1");
        fake.state().cut_power("w1");
        let dir = if forgets { second.path() } else { first.path() };
        lifeline(&fake, dir, 60).await;
        assert_eq!(whole(&fake, &format!("second, forgets: {forgets}")), "w2");
        assert_eq!(recoveries(dir).last().unwrap().point.as_ref(), points.last());
    }
}

/// Two workers die. The broken power control of one does not hold up the machines of the other.
#[tokio::test(start_paused = true)]
async fn a_stuck_power_control_holds_up_its_own_worker_only() {
    let mut state = fake::State::default();
    for name in ["w0", "w1", "w2"] {
        state.add_worker(name, 4096);
    }
    for (name, worker) in [("a", "w0"), ("b", "w0"), ("shop", "w1")] {
        let id = state.add_machine(name, worker);
        state.add_point(&id, PointState::Ready);
    }
    state.stuck_power = Some("w0".into());
    let fake = Fake::new(state);
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(18)).await;
    fake.state().seem_dead("w0");
    fake.state().cut_power("w1");
    sleep(Duration::from_secs(10)).await;
    let shop = recoveries(dir.path()).into_iter().find(|one| one.machine == "shop").unwrap();
    assert_eq!((shop.result, shop.to.as_deref()), (Outcome::Done, Some("w2")));
    sleep(Duration::from_secs(40)).await;
    running.abort();
    let others: Vec<_> = recoveries(dir.path()).into_iter().filter(|one| one.machine != "shop").collect();
    assert!(others.len() == 2 && others.iter().all(|one| one.result == Outcome::Failed && one.step() == Step::Fencing));
}

/// How many ready points have the memory of this boot. Panics when the newest one, which a restore takes, is of another.
fn good_points(fake: &Fake, boot: u32) -> usize {
    let state = fake.state();
    let ready = usable(state.points.values().cloned().collect());
    assert!(ready.first().is_none_or(|newest| state.boots[&newest.id] == boot), "the newest has no memory");
    ready.iter().filter(|point| state.boots[&point.id] == boot).count()
}

fn boot_of_shop(fake: &Fake) -> u32 {
    let state = fake.state();
    state.boots[&state.named("shop")[0].id]
}

/// Lifeline protects `shop` for 20 seconds, then its worker restarts faster than virtax notices.
async fn after_a_quick_restart() -> (Fake, TempDir, tokio::task::JoinHandle<()>, u32) {
    let (fake, shop, _) = cluster();
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    let boot = fake.state().boots[&shop];
    fake.state().restart("w0");
    assert_ne!(fake.state().boots[&shop], boot);
    sleep(Duration::from_secs(40)).await;
    (fake, dir, running, boot)
}

#[tokio::test(start_paused = true)]
async fn a_restart_that_virtax_does_not_notice_keeps_the_good_points() {
    let (fake, dir, running, boot) = after_a_quick_restart().await;
    let [one] = &recoveries(dir.path())[..] else { panic!("one record: {:#?}", recoveries(dir.path())) };
    assert!(one.restarted && one.blocks() && one.from.as_deref() == Some("w0") && one.new_machine.is_none());
    assert!(one.advice().contains("resurgo restore shop"));
    assert_eq!(good_points(&fake, boot), 3);
    let captures = fake.state().captures;
    sleep(Duration::from_secs(60)).await;
    assert_eq!(fake.state().captures, captures, "no new snapshots");
    assert_eq!(good_points(&fake, boot), 3);

    ask(dir.path(), "r1", "shop", None);
    sleep(Duration::from_secs(120)).await;
    let context = "after a restore by hand";
    whole(&fake, context);
    assert_eq!(boot_of_shop(&fake), boot, "{context}: the memory is back");
    assert!(fake.state().captures > captures + 5, "{context}: it is protected again");
    let all = recoveries(dir.path());
    assert!(all.len() == 2 && all[1].result == Outcome::Done, "{all:#?}");
    running.abort();
}

#[tokio::test(start_paused = true)]
async fn a_failed_restore_after_a_restart_keeps_the_good_points() {
    let (fake, dir, running, boot) = after_a_quick_restart().await;
    ask(dir.path(), "r1", "shop", Some("pnt_typo"));
    sleep(Duration::from_secs(30)).await;
    assert_eq!(good_points(&fake, boot), 3, "after a typo");
    // The worker dies while its power control is broken, so the old copy cannot be stopped.
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    ask(dir.path(), "r2", "shop", None);
    sleep(Duration::from_secs(120)).await;
    fake.state().come_back("w0");
    sleep(Duration::from_secs(60)).await;
    assert_eq!(good_points(&fake, boot), 3, "after a restore that failed");
    running.abort();
}

#[tokio::test(start_paused = true)]
async fn a_machine_that_restarted_can_go_on_without_its_memory() {
    let (fake, dir, running, _) = after_a_quick_restart().await;
    let shop = fake.state().named("shop")[0].id.clone();
    let label = |value: &str| {
        fake.state().machines.get_mut(&shop).unwrap().labels.insert(PROTECT.into(), value.into());
    };
    label("false");
    sleep(Duration::from_secs(5)).await;
    label("true");
    let captures = fake.state().captures;
    sleep(Duration::from_secs(60)).await;
    let now = fake.state().boots[&shop];
    assert_eq!((recoveries(dir.path()).len(), good_points(&fake, now)), (1, 3));
    assert!(fake.state().captures > captures + 5);
    running.abort();
}

/// The good points are what a recovery needs, so the restart must not stand in its way.
#[tokio::test(start_paused = true)]
async fn a_worker_that_dies_after_a_restart_gives_the_old_memory_back() {
    let (fake, dir, running, boot) = after_a_quick_restart().await;
    fake.state().cut_power("w0");
    sleep(Duration::from_secs(60)).await;
    running.abort();
    assert_eq!(whole(&fake, ""), "w1");
    assert_eq!(boot_of_shop(&fake), boot);
    let all = recoveries(dir.path());
    assert!(all.len() == 2 && all[1].result == Outcome::Done, "{all:#?}");
}

#[tokio::test(start_paused = true)]
async fn a_machine_that_a_person_stopped_and_started_is_protected_again() {
    let (fake, shop, _) = cluster();
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    let set = |phase| fake.state().machines.get_mut(&shop).unwrap().phase = phase;
    set(Phase::Stopped);
    sleep(Duration::from_secs(5)).await;
    *fake.state().boots.get_mut(&shop).unwrap() += 1000;
    set(Phase::Running);
    sleep(Duration::from_secs(40)).await;
    running.abort();
    let now = fake.state().boots[&shop];
    assert_eq!((recoveries(dir.path()).len(), good_points(&fake, now)), (0, 3));
}

#[tokio::test(start_paused = true)]
async fn a_machine_that_virtax_cannot_look_into_is_protected_all_the_same() {
    let (fake, ..) = cluster();
    fake.state().closed_machines = true;
    let dir = state_dir();
    lifeline(&fake, dir.path(), 60).await;
    assert!(fake.state().captures > 8);
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    assert_eq!(whole(&fake, ""), "w1");
}

/// The worker restarts at every moment of a snapshot, with Lifeline running, or killed there and started again.
#[test]
fn a_restart_at_any_moment_keeps_a_good_point() {
    let cases: Vec<_> = (0..60).flat_map(|at| [(at, false), (at, true)]).collect();
    let hits = each(&cases, |&(at, killed)| {
        simulated(async {
            let (fake, shop, _) = cluster();
            fake.state().capture_takes = Duration::from_millis(400);
            let boot = fake.state().boots[&shop];
            let dir = state_dir();
            let start = || tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
            let mut running = start();
            // One snapshot every 5 s, and what belongs to it takes less than 0.6 s.
            sleep(Duration::from_millis(15_000 + at * 10)).await;
            let hit = fake.state().points.values().filter(|point| point.state == PointState::Keeping).count() > 0;
            fake.state().restart("w0");
            if killed {
                running.abort();
                let _ = (&mut running).await;
                sleep(Duration::from_secs(3)).await;
                running = start();
            }
            sleep(Duration::from_secs(60)).await;
            running.abort();
            let context = format!("{at}, killed: {killed}");
            assert_eq!(good_points(&fake, boot), 3, "{context}");
            let all = recoveries(dir.path());
            assert!(all.len() == 1 && all[0].restarted, "{context}: {all:#?}");
            hit
        })
    });
    assert!(hits.contains(&true) && hits.contains(&false), "some hit a snapshot, some came between two");
}

/// `boots.json` as the first version wrote it, without the boot of each point. Only the last few points are remembered.
#[test]
fn the_boot_of_each_point_is_remembered() {
    let dir = state_dir();
    let old = r#"{"shop": {"machine": "mch_1", "boot": "a", "point": "pnt_1",
        "made": {"secs_since_epoch": 1, "nanos_since_epoch": 0}}}"#;
    std::fs::write(dir.path().join("boots.json"), old).unwrap();
    let journal = Journal::open(dir.path()).unwrap();
    let known = journal.boot("shop").unwrap();
    assert_eq!((known.of("pnt_1"), known.of("pnt_2")), (Some("a"), None));
    for (point, boot) in [("pnt_2", "a"), ("pnt_3", "b"), ("pnt_4", "b")] {
        journal.save_boot("shop", "mch_1", boot, (point, SystemTime::now()), 2).unwrap();
    }
    let known = Journal::open(dir.path()).unwrap().boot("shop").unwrap();
    assert_eq!(["pnt_2", "pnt_3", "pnt_4"].map(|point| known.knows(point)), [false, true, true]);
    assert_eq!(known.of("pnt_3"), Some("b"));
}

/// The worker that gets the machine restarts at every moment of the recovery and of the seconds after it. Lifeline keeps
/// running, or is started again at that moment. A snapshot of the machine without its memory must not count as good.
#[test]
fn a_restart_of_the_new_worker_does_not_cost_the_memory() {
    let cases: Vec<_> = (0..120)
        .flat_map(|at| [(at * 100, false, 0), (at * 100, true, 0), (at * 100, false, 1200), (at * 100, true, 1200)])
        .collect();
    let alerts = each(&cases, |&(at, lifeline_too, start_takes)| {
        simulated(async {
            let (fake, shop, _) = cluster();
            let dir = state_dir();
            let start = || tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
            let mut running = start();
            sleep(Duration::from_secs(20)).await;
            let boot = fake.state().boots[&shop];
            fake.state().start_takes = Duration::from_millis(start_takes);
            fake.state().cut_power("w0");
            sleep(Duration::from_millis(at)).await;
            if lifeline_too {
                running.abort();
                let _ = (&mut running).await;
            }
            fake.state().restart("w1");
            if lifeline_too {
                running = start();
            }
            sleep(Duration::from_secs(90)).await;
            running.abort();
            let context = format!("{at} ms, Lifeline too: {lifeline_too}, a start takes {start_takes} ms");
            assert!(good_points(&fake, boot) > 0, "{context}");
            let last = recoveries(dir.path()).pop().unwrap();
            assert!(boot_of_shop(&fake) == boot || last.restarted, "{context}: nobody noticed: {last:#?}");
            last.restarted
        })
    });
    let noticed = alerts.iter().filter(|restarted| **restarted).count();
    assert!(noticed > 0 && noticed < cases.len(), "both before and after the machine was restored: {noticed}");
}

/// The power is cut while there are only one or a few points. The memory comes back, so nobody is told that it is lost.
#[test]
fn a_power_cut_soon_after_the_first_point_is_no_restart() {
    let cases: Vec<_> = (1..=60).flat_map(|at| [(at * 200, false), (at * 200, true)]).collect();
    each(&cases, |&(at, strict)| {
        simulated(async {
            let (fake, dir) = (strict_cluster(), state_dir());
            let boot = boot_of_shop(&fake);
            let setting = setting_with(&fake, dir.path(), Duration::from_secs(2), strict);
            let running = tokio::spawn(Engine::start(setting).unwrap().run());
            sleep(Duration::from_millis(at)).await;
            fake.state().cut_power("w0");
            sleep(Duration::from_secs(90)).await;
            running.abort();
            let last = recoveries(dir.path()).pop().unwrap();
            assert_eq!(boot_of_shop(&fake), boot, "{at} ms, strict: {strict}: {last:#?}");
            assert!(!last.restarted, "{at} ms, strict: {strict}: the memory is there, and Lifeline says it is lost");
        })
    });
}

/// The newest point was not checked for a restart, so an older one that was is used first.
/// The last good point is of a restored copy that is now gone, as after a recovery.
#[tokio::test(start_paused = true)]
async fn a_point_that_was_not_checked_comes_last() {
    let (fake, _, points) = cluster();
    let dir = state_dir();
    let made = fake.state().points[&points[1]].made;
    let journal = Journal::open(dir.path()).unwrap();
    journal.save_boot("shop", "mch_new", "a", (&points[1], made), 8).unwrap();
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    whole(&fake, "from the checked point");
    assert_eq!(recoveries(dir.path())[0].point.as_ref(), Some(&points[1]));
}

/// After a restart, the newer points of that machine are removed, but not those of another one that had its name.
#[tokio::test(start_paused = true)]
async fn a_restart_does_not_remove_another_machines_points() {
    let (fake, ..) = cluster();
    let dir = state_dir();
    let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    let mut other = fake.state().points.values().next().unwrap().clone();
    (other.id, other.of) = ("pnt_other".into(), "mch_other".into());
    other.made = SystemTime::now() + Duration::from_secs(3600);
    fake.state().points.insert(other.id.clone(), other);
    fake.state().restart("w0");
    sleep(Duration::from_secs(20)).await;
    running.abort();
    assert!(recoveries(dir.path())[0].restarted);
    assert!(fake.state().points.contains_key("pnt_other"));
}

/// In strict mode, the writes that were confirmed are in the point that is kept. The machine restarts at every moment.
#[test]
fn a_restart_in_strict_mode_loses_no_confirmed_write() {
    let cases: Vec<_> = (0..100).map(|at| at * 20).collect();
    each(&cases, |&at| {
        simulated(async {
            let (fake, dir) = (strict_cluster(), state_dir());
            let boot = boot_of_shop(&fake);
            let next = strictly(&fake, dir.path(), 0, Duration::from_millis(3000 + at)).await;
            let before = fake.state().confirmed.len();
            fake.state().restart("w0");
            strictly(&fake, dir.path(), next, Duration::from_secs(20)).await;
            assert!(before > 0 && good_points(&fake, boot) > 0, "{at}");
            assert!(recoveries(dir.path())[0].restarted, "{at}");
            let state = fake.state();
            let newest = usable(state.points.values().cloned().collect()).remove(0);
            let lost: Vec<_> = state.confirmed.difference(&state.writes[&newest.id]).collect();
            assert!(lost.is_empty(), "{at}: confirmed, but not in the point that is kept: {lost:?}");
        })
    });
}

/// As above, but Lifeline keeps running through the restart, so the proxy still holds replies from before it.
#[test]
fn a_restart_in_strict_mode_with_lifeline_running_loses_no_confirmed_write() {
    let cases: Vec<_> = (0..100).map(|at| at * 20).collect();
    each(&cases, |&at| {
        simulated(async {
            let (fake, dir) = (strict_cluster(), state_dir());
            let boot = boot_of_shop(&fake);
            let mut before = 0;
            let restart = async {
                sleep(Duration::from_millis(3000 + at)).await;
                before = fake.state().confirmed.len();
                fake.state().restart("w0");
                std::future::pending::<()>().await
            };
            tokio::select! {
                _ = strictly(&fake, dir.path(), 0, Duration::from_secs(25)) => {}
                () = restart => {}
            }
            assert!(before > 0 && good_points(&fake, boot) > 0, "{at}");
            assert!(recoveries(dir.path())[0].restarted, "{at}");
            let state = fake.state();
            let newest = usable(state.points.values().cloned().collect()).remove(0);
            let lost: Vec<_> = state.confirmed.difference(&state.writes[&newest.id]).collect();
            assert!(lost.is_empty(), "{at}: confirmed, but not in the point that is kept: {lost:?}");
        })
    });
}

/// After a restart, points are taken, but the machine cannot say yet that it has restarted. Its worker dies then, or
/// only much later.
#[tokio::test(start_paused = true)]
async fn a_point_that_was_not_checked_is_not_what_comes_back() {
    for dies_after in [3, 15, 61, 200] {
        let (fake, ..) = cluster();
        let (dir, boot) = (state_dir(), boot_of_shop(&fake));
        let running = tokio::spawn(Engine::start(setting(&fake, dir.path())).unwrap().run());
        sleep(Duration::from_secs(20)).await;
        fake.state().mute_machines = true;
        fake.state().restart("w0");
        sleep(Duration::from_secs(dies_after)).await;
        fake.state().cut_power("w0");
        sleep(Duration::from_secs(60)).await;
        running.abort();
        assert_eq!(whole(&fake, &format!("{dies_after}")), "w1");
        assert_eq!(boot_of_shop(&fake), boot, "died after {dies_after} s");
    }
}

/// What `resurgo status` and the status API say, through a recovery that works and one that fails.
#[tokio::test(start_paused = true)]
async fn status_says_what_a_person_has_to_know() {
    let (fake, temp) = (cluster().0, state_dir());
    let dir = temp.path().join("not there yet");
    let config = setting(&fake, temp.path()).config.clone();
    let config = Config { state_dir: dir.clone(), ..config };
    let shop = async || {
        let status = Status::read(&fake, &config).await.unwrap();
        status.machines.into_iter().find(|one| one.name == "shop").unwrap()
    };
    let before = shop().await;
    assert_eq!((before.state, before.worker.as_deref()), (State::Protected, Some("w0")));
    assert!(before.newest.is_some() && before.problem.is_none());
    assert!(!dir.exists(), "asking changes nothing");

    let running = tokio::spawn(Engine::start(setting(&fake, &dir)).unwrap().run());
    sleep(Duration::from_secs(20)).await;
    fake.state().cut_power("w0");
    while shop().await.state != State::Recovering {
        sleep(Duration::from_millis(50)).await;
    }
    sleep(Duration::from_secs(60)).await;
    let after = shop().await;
    assert_eq!((after.state, after.worker.as_deref()), (State::Protected, Some("w1")));

    fake.state().restart("w1");
    sleep(Duration::from_secs(20)).await;
    let failed = shop().await;
    assert_eq!(failed.state, State::Failed);
    let problem = failed.problem.unwrap();
    assert!(problem.reason.contains("without its memory") && problem.advice.contains("resurgo restore shop"));
    let last = recoveries(&dir).pop().unwrap();
    assert_eq!(Status::read(&fake, &config).await.unwrap().recoveries.last().unwrap().id, last.id);

    fake.state().machines.retain(|_, machine| machine.name != "shop");
    let gone = shop().await;
    assert_eq!((gone.state, gone.worker), (State::Failed, None), "it is still shown");
    running.abort();
}

/// The states that a recovery from start to end does not show.
#[tokio::test(start_paused = true)]
async fn status_tells_the_states_apart() {
    let (fake, shop, points) = cluster();
    let dir = state_dir();
    let context = setting(&fake, dir.path());
    let read = async || Status::read(&fake, &context.config).await.unwrap().machines;
    let state = async || read().await.remove(0).state;
    let other = fake.state().add_machine("other", "w1");
    fake.state().machines.get_mut(&other).unwrap().labels.clear();
    let [one] = &read().await[..] else { panic!("only machines with the label") };
    assert_eq!(one.newest.as_ref().map(|point| &point.id), points.last());

    // Neither a request that was turned down nor a failure that Lifeline gets over by itself needs a person.
    let mut last = new_recovery(&context, &fake.state().machines[&shop].clone(), Timestamp::now(), None);
    last.result = Outcome::Failed;
    for (refused, may_retry) in [(true, false), (false, true)] {
        (last.refused, last.may_retry) = (refused, may_retry);
        context.journal.save(&last).unwrap();
        let one = read().await.remove(0);
        assert!(one.state == State::Protected && one.problem.is_none(), "{refused} {may_retry}: {one:?}");
    }

    fake.state().machines.get_mut(&shop).unwrap().phase = Phase::Stopped;
    assert_eq!(state().await, State::Unprotected, "it does not run");
    fake.state().machines.get_mut(&shop).unwrap().phase = Phase::Running;
    fake.state().points.clear();
    assert_eq!(state().await, State::Unprotected, "there is no snapshot");

    // The old copy is gone, and the new one is not there yet.
    last.result = Outcome::Running;
    context.journal.save(&last).unwrap();
    fake.state().machines.remove(&shop);
    let one = read().await.remove(0);
    assert_eq!((one.state, one.worker), (State::Recovering, None));
}

/// Lifeline protects neither, so `resurgo status` may not call them protected.
#[tokio::test(start_paused = true)]
async fn status_does_not_call_two_machines_with_one_name_protected() {
    let (fake, dir) = (cluster().0, state_dir());
    let other = fake.state().add_machine("shop", "w1");
    let config = setting(&fake, dir.path()).config.clone();
    let read = async || Status::read(&fake, &config).await.unwrap().machines;
    let [one] = &read().await[..] else { panic!("one row for the name") };
    assert_eq!((one.state, &one.worker), (State::Unprotected, &None));
    assert!(one.problem.as_ref().unwrap().reason.contains("2 protected machines"));
    fake.state().machines.get_mut(&other).unwrap().labels.clear();
    let one = read().await.remove(0);
    assert!(one.state == State::Protected && one.problem.is_none(), "{one:?}");
}

/// Lifeline then releases no reply, because the proxy cannot tell whose snapshot covers one.
#[tokio::test(start_paused = true)]
async fn status_says_that_strict_mode_covers_one_machine_only() {
    let (fake, dir) = (cluster().0, state_dir());
    let strict = Config { strict: true, ..setting(&fake, dir.path()).config.clone() };
    let read = async |config: &Config| Status::read(&fake, config).await.unwrap();
    assert!(read(&strict).await.no_replies.is_none(), "one machine is what strict mode is for");

    // It has no snapshot yet, but counts all the same.
    let cart = fake.state().add_machine("cart", "w1");
    let both = read(&strict).await;
    let problem = both.no_replies.expect("two machines");
    assert!(problem.reason.contains("there are 2") && problem.reason.contains("shop"), "{problem:?}");
    let shop = both.machines.iter().find(|one| one.name == "shop").unwrap();
    assert_eq!((shop.state, &shop.problem), (State::Protected, &Some(problem)), "the status API shows this one");

    let normal = read(&Config { strict: false, ..strict.clone() }).await;
    assert!(normal.no_replies.is_none() && normal.machines.iter().all(|one| one.problem.is_none()));
    // Lifeline also counts one that does not run, and one that shares its name.
    fake.state().machines.get_mut(&cart).unwrap().phase = Phase::Stopped;
    assert!(read(&strict).await.no_replies.is_some());
    fake.state().machines.get_mut(&cart).unwrap().name = "shop".into();
    assert!(read(&strict).await.no_replies.is_some());
    fake.state().machines.get_mut(&cart).unwrap().labels.clear();
    assert!(read(&strict).await.no_replies.is_none());
}

/// What to do about a failed recovery is more urgent, and `problem` has room for only one of them.
#[tokio::test(start_paused = true)]
async fn strict_mode_does_not_hide_why_a_machine_failed() {
    let (fake, dir) = (cluster().0, state_dir());
    fake.state().add_machine("cart", "w1");
    fake.state().power_is_broken = true;
    fake.state().seem_dead("w0");
    lifeline(&fake, dir.path(), 120).await;
    let strict = Config { strict: true, ..setting(&fake, dir.path()).config.clone() };
    let status = Status::read(&fake, &strict).await.unwrap();
    let shop = status.machines.iter().find(|one| one.name == "shop").unwrap();
    assert!(shop.state == State::Failed && status.no_replies.is_some(), "{shop:?}");
    assert!(shop.problem.is_some() && shop.problem != status.no_replies, "{shop:?}");
}

/// The warning comes before any failure, and only while there is a lack of room. Every machine of a worker has to fit.
#[tokio::test(start_paused = true)]
async fn a_lack_of_room_is_known_before_the_worker_dies() {
    let (fake, dir) = (cluster().0, state_dir());
    let config = setting(&fake, dir.path()).config.clone();
    let lacking = async || {
        let all = Status::read(&fake, &config).await.unwrap().machines;
        all.into_iter().filter_map(|one| Some((one.name, one.no_room?.reason))).collect::<Vec<_>>()
    };
    let room = |mib: u64| fake.state().workers.get_mut("w1").unwrap().room = Some(mib * fake::MIB);
    room(512);
    assert_eq!(lacking().await, []);
    room(511);
    let [(name, reason)] = &lacking().await[..] else { panic!("shop does not fit") };
    assert!(name == "shop" && reason.contains("needs 512 MiB") && reason.contains("511 MiB left, on w1"), "{reason}");

    // Each of the two fits, but not both.
    fake.state().add_machine("cart", "w0");
    room(1023);
    assert_eq!(lacking().await.len(), 1);
    room(1024);
    assert_eq!(lacking().await, []);
    fake.state().workers.get_mut("w1").unwrap().open = false;
    let none = lacking().await;
    assert!(none.len() == 2 && none[0].1.contains("no other worker"), "{none:?}");
}

thread_local! {
    /// What was logged on this thread. Every test has a thread of its own.
    static LOG: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

struct Here;

impl std::io::Write for Here {
    fn write(&mut self, text: &[u8]) -> std::io::Result<usize> {
        LOG.with_borrow_mut(|log| log.write(text))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// What Lifeline logs in this much simulated time, line by line.
async fn logged(fake: &Fake, dir: &Path, seconds: u64) -> Vec<String> {
    // One logger for all tests: with one for each, tracing loses lines when tests run at the same time.
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| tracing_subscriber::fmt().with_ansi(false).with_writer(|| Here).init());
    LOG.take();
    lifeline(fake, dir, seconds).await;
    String::from_utf8(LOG.take()).unwrap().lines().map(Into::into).collect()
}

/// The worker dies while no other has room. The log warned before, and does not call that room when it happens.
#[tokio::test(start_paused = true)]
async fn the_log_warns_once_and_does_not_take_it_back_when_the_worker_dies() {
    let (fake, dir) = (cluster().0, state_dir());
    fake.state().workers.get_mut("w1").unwrap().room = Some(100 * fake::MIB);
    let later = fake.clone();
    tokio::spawn(async move {
        sleep(Duration::from_secs(30)).await;
        later.state().cut_power("w0");
    });
    let log = logged(&fake, dir.path(), 90).await;
    let count = |words: &str| log.iter().filter(|line| line.contains(words)).count();
    assert_eq!(count("shop would not come back if w0 died"), 1, "{log:#?}");
    assert_eq!(count("no healthy worker has room"), 1, "{log:#?}");
    assert_eq!(count("has room for it again"), 0, "{log:#?}");
}

/// After a recovery on two workers there is nowhere left to go, until the dead worker is back.
#[tokio::test(start_paused = true)]
async fn after_a_recovery_a_dead_worker_is_no_room() {
    let (fake, dir) = (cluster().0, state_dir());
    let config = setting(&fake, dir.path()).config.clone();
    fake.state().cut_power("w0");
    let log = logged(&fake, dir.path(), 60).await;
    assert_eq!(log.iter().filter(|line| line.contains("shop would not come back if w1 died")).count(), 1, "{log:#?}");
    let shop = Status::read(&fake, &config).await.unwrap().machines.remove(0);
    assert!(shop.state == State::Protected && shop.no_room.is_some(), "{shop:?}");
}

/// Machines that share a name are not restored, so they take no room from the others.
#[tokio::test(start_paused = true)]
async fn machines_that_share_a_name_take_no_room() {
    let (fake, dir) = (cluster().0, state_dir());
    let config = setting(&fake, dir.path()).config.clone();
    fake.state().workers.get_mut("w1").unwrap().room = Some(1000 * fake::MIB);
    for _ in 0..2 {
        let cart = fake.state().add_machine("cart", "w0");
        fake.state().machines.get_mut(&cart).unwrap().memory = 600 * fake::MIB;
    }
    let machines = Status::read(&fake, &config).await.unwrap().machines;
    assert!(machines.iter().all(|one| one.no_room.is_none()), "{machines:?}");
}

/// Two workers with servers that Lifeline watches itself, and `shop` behind a proxy that catches up.
fn watched_cluster() -> Fake {
    let fake = strict_cluster();
    let mut state = fake.state();
    state.log = Some(fake::Log::default());
    for (name, worker) in &mut state.workers {
        worker.address = Some(name.clone());
    }
    drop(state);
    fake
}

/// Virtax notices a power cut 15 seconds later. Lifeline is long done by then.
#[tokio::test(start_paused = true)]
async fn a_server_without_power_is_noticed_before_virtax_does() {
    let (fake, dir) = (watched_cluster(), state_dir());
    let next = strictly(&fake, dir.path(), 0, Duration::from_secs(12)).await;
    let told = fake.state().confirmed.len();
    assert!(told > 200, "only {told} writes were confirmed: nobody waits for a snapshot");
    let old = fake.state().named("shop")[0].id.clone();
    // The first look needs a moment, because every run of this starts a new Lifeline.
    strictly(&fake, dir.path(), next, Duration::from_secs(1)).await;
    fake.state().pull_the_plug("w0");
    strictly_watching(&fake, dir.path(), 5000, Duration::from_secs(1), Duration::from_secs(2)).await;
    {
        let state = fake.state();
        assert!(state.workers["w0"].alive, "virtax has not noticed yet");
        assert_eq!(state.routes["port-shop"], state.executing.keys().next().unwrap().clone());
        assert_eq!(state.executing.values().next().unwrap(), "w1");
        assert!(state.machines.contains_key(&old), "virtax cannot let go of the old record yet");
    }
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result, all[0].left_behind), (1, Outcome::Done, true));
    assert!(all[0].heard.unwrap().writes > 0, "{:?}", all[0].heard);
    // Later the old record goes too.
    strictly(&fake, dir.path(), 9000, Duration::from_secs(20)).await;
    assert_eq!(whole(&fake, ""), "w1");
    assert!(!recoveries(dir.path())[0].left_behind);
    no_confirmed_write_is_lost(&fake, "");
}

/// Runs Lifeline, which first sees every server answer for `before`.
async fn strictly_watching(fake: &Fake, dir: &Path, first: u32, before: Duration, time: Duration) {
    let off: BTreeSet<_> = std::mem::take(&mut fake.state().silent_servers);
    let powered: BTreeSet<_> = std::mem::take(&mut fake.state().powered_off);
    let again = async {
        sleep(before).await;
        fake.state().silent_servers = off;
        fake.state().powered_off = powered;
        std::future::pending::<()>().await
    };
    tokio::select! {
        _ = strictly(fake, dir, first, before + time) => {}
        () = again => {}
    }
}

/// As `strict_mode_loses_no_confirmed_write`, but with a proxy that catches up, and with servers that lose their power
/// under the eyes of Lifeline itself.
#[test]
fn catching_up_loses_nothing_and_repeats_nothing() {
    let kill = |at, after_effect| Some(Plan { trouble: Trouble::Kill, at, after_effect });
    let outage = |at, after_effect| Some(Plan { trouble: Trouble::Outage, at, after_effect });
    let mut cases: Vec<_> = (0..6000).step_by(67).map(|cut_ms| (cut_ms, None)).collect();
    let calls = each(&cases, |&(cut_ms, _)| simulated(survive_catching_up(cut_ms, None)));
    let calls = calls.into_iter().max().unwrap();
    assert!(calls > 50, "only {calls} calls");
    for after_effect in [false, true] {
        for trouble in [kill, outage] {
            cases.extend((0..calls).map(|at| (at as u64 * 97 % 6000, trouble(at, after_effect))));
        }
    }
    each(&cases, |&(cut_ms, plan)| simulated(survive_catching_up(cut_ms, plan)));
    println!("{} cases, {calls} calls", cases.len());
}

/// The service inside the machine is down for a while, so its last write never ends and no new snapshot counts. Then its
/// server dies too. The last snapshot that counted still has to be there.
#[tokio::test(start_paused = true)]
async fn snapshots_that_do_not_count_never_replace_the_last_one_that_does() {
    let (fake, dir) = (watched_cluster(), state_dir());
    let script = async {
        sleep(Duration::from_secs(20)).await;
        fake.state().proxy_is_silent = true;
        sleep(Duration::from_secs(90)).await;
        fake.state().proxy_is_silent = false;
        fake.state().pull_the_plug("w0");
        // Until virtax has let go of the old record too.
        sleep(Duration::from_secs(40)).await;
    };
    tokio::select! {
        () = script => {}
        _ = strictly(&fake, dir.path(), 0, Duration::from_secs(1000)) => {}
    }
    let all = recoveries(dir.path());
    assert_eq!(all[0].result, Outcome::Done, "{:?}", all[0].reason);
    assert_eq!(whole(&fake, ""), "w1");
    no_confirmed_write_is_lost(&fake, "");
}

/// One Lifeline runs all the time, unless it is killed: then another one starts a second later.
async fn survive_catching_up(cut_ms: u64, plan: Option<Plan>) -> usize {
    let context = format!("cut after {cut_ms} ms, {plan:?}");
    let (fake, dir) = (watched_cluster(), state_dir());
    let mut calls = 0;
    let script = async {
        sleep(Duration::from_millis(3000 + cut_ms)).await;
        assert!(!fake.state().confirmed.is_empty(), "{context}");
        fake.state().pull_the_plug("w0");
        fake.plan(plan);
        sleep(Duration::from_secs(4)).await;
        calls = fake.calls();
        // An outage of the control server lasts 70 s.
        sleep(Duration::from_secs(if plan.is_some() { 120 } else { 30 })).await;
        fake.plan(None);
        fake.state().power_on("w0");
        sleep(Duration::from_secs(25)).await;
    };
    let mut next = 0;
    let lifelines = async {
        loop {
            next = strictly(&fake, dir.path(), next, Duration::from_secs(1000)).await;
            fake.plan(None);
            sleep(Duration::from_secs(1)).await;
        }
    };
    tokio::select! {
        () = script => {}
        () = lifelines => {}
    }
    assert_eq!(whole(&fake, &context), "w1");
    no_confirmed_write_is_lost(&fake, &context);
    let state = fake.state();
    let (newest, tried) = (state.confirmed.last().copied().unwrap_or_default(), state.tried);
    assert!(tried > 1000 && newest + 20 > tried, "{context}: no reply went out after write {newest} of {tried}");
    calls
}

/// The proxy was started again, so it does not know what clients were told after the last snapshot.
#[tokio::test(start_paused = true)]
async fn nothing_is_restored_from_a_snapshot_that_cannot_catch_up() {
    let (fake, dir) = (watched_cluster(), state_dir());
    strictly(&fake, dir.path(), 0, Duration::from_secs(12)).await;
    fake.state().log = Some(fake::Log::default());
    fake.state().cut_power("w0");
    strictly(&fake, dir.path(), 9000, Duration::from_secs(30)).await;
    let all = recoveries(dir.path());
    let why = all[0].reason.clone().unwrap();
    assert!(why.contains("the strict proxy does not know what shop was told after"), "{why}");
    assert!(why.contains("--point pnt_"), "{why}");
    let point = usable(fake.state().points.values().cloned().collect())[0].id.clone();
    ask(dir.path(), "r1", "shop", Some(&point));
    strictly(&fake, dir.path(), 9000, Duration::from_secs(40)).await;
    assert_eq!(whole(&fake, "a person accepted the loss"), "w1");
}

/// A frozen or cut-off server has power, and nobody says that it is off. After three seconds it loses that power.
#[tokio::test(start_paused = true)]
async fn a_silent_server_loses_its_power_first() {
    let (fake, dir) = (watched_cluster(), state_dir());
    let silent = async {
        sleep(Duration::from_secs(8)).await;
        fake.state().silent_servers.insert("w0".into());
        sleep(Duration::from_millis(2500)).await;
        assert!(fake.state().powered_off.is_empty(), "it may still answer");
        sleep(Duration::from_millis(2500)).await;
        assert!(fake.state().powered_off.contains("w0"));
        assert_eq!(fake.state().executing.values().collect::<Vec<_>>(), ["w1"]);
        // Virtax says so 15 seconds after the power is off, and only then is the old record gone.
        sleep(Duration::from_secs(20)).await;
    };
    tokio::select! {
        () = silent => {}
        _ = strictly(&fake, dir.path(), 0, Duration::from_secs(100)) => unreachable!(),
    }
    assert_eq!(whole(&fake, ""), "w1");
    no_confirmed_write_is_lost(&fake, "");
}

/// A short silence costs nobody anything. Neither does one of all servers: then the fault is ours, also if they fall
/// silent one after the other, and come back like that.
#[test]
fn a_blip_and_our_own_blindness_cut_no_power() {
    let mut cases = Vec::new();
    for first in ["w0", "w1"] {
        for apart_ms in (0..=600).step_by(50).chain([1000, 2500]) {
            cases.extend([3000, 3150, 20_000].map(|silent_ms| (first, apart_ms, silent_ms)));
        }
    }
    each(&cases, |&case| simulated(survive_blindness(case)));
}

async fn survive_blindness((first, apart_ms, silent_ms): (&'static str, u64, u64)) {
    let context = format!("{first} first, by {apart_ms} ms, for {silent_ms} ms");
    let second = if first == "w0" { "w1" } else { "w0" };
    let (fake, dir) = (watched_cluster(), state_dir());
    let apart = || sleep(Duration::from_millis(apart_ms));
    let script = async {
        for server in [first, second] {
            sleep(Duration::from_secs(5)).await;
            fake.state().silent_servers.insert(server.into());
            sleep(Duration::from_millis(2500)).await;
            fake.state().silent_servers.clear();
        }
        sleep(Duration::from_secs(5)).await;
        fake.state().silent_servers.insert(first.into());
        apart().await;
        fake.state().silent_servers.insert(second.into());
        sleep(Duration::from_millis(silent_ms)).await;
        fake.state().silent_servers.remove(second);
        apart().await;
        fake.state().silent_servers.clear();
        sleep(Duration::from_secs(8)).await;
    };
    tokio::select! {
        () = script => {}
        _ = strictly(&fake, dir.path(), 0, Duration::from_secs(100)) => unreachable!(),
    }
    assert!(fake.state().powered_off.is_empty(), "{context}");
    assert!(recoveries(dir.path()).is_empty(), "{context}");
    assert_eq!(whole(&fake, &context), "w0");
}

/// Somebody turns on a firewall that drops everything it was not told about. The server and its machines are well.
#[tokio::test(start_paused = true)]
async fn a_firewall_costs_no_healthy_server_its_power() {
    for (walled, back_within) in [("w0", 25), ("w1", 2)] {
        let (fake, dir) = (watched_cluster(), state_dir());
        let story = async {
            sleep(Duration::from_secs(8)).await;
            fake.state().walled.insert(walled.into());
            sleep(Duration::from_secs(60)).await;
            assert!(fake.state().powered_off.is_empty(), "{walled}");
            assert!(recoveries(dir.path()).is_empty(), "{walled}");
            assert_eq!(fake.state().asked_elsewhere, 1, "{walled}: an SSH server listens there");
            // A real failure is still found: at once if the power switch tells, and otherwise by virtax.
            fake.state().pull_the_plug("w0");
            sleep(Duration::from_secs(back_within)).await;
            assert_eq!(running(&fake), "w1", "{walled}");
            sleep(Duration::from_secs(40)).await;
            // The firewall lets it through again, and the server is watched as before.
            fake.state().walled.clear();
            fake.state().power_on("w0");
            sleep(Duration::from_secs(8)).await;
            fake.state().pull_the_plug("w1");
            sleep(Duration::from_secs(2)).await;
            assert_eq!(running(&fake), "w0", "{walled}");
            sleep(Duration::from_secs(40)).await;
        };
        tokio::select! {
            () = story => {}
            _ = strictly(&fake, dir.path(), 0, Duration::from_secs(1000)) => unreachable!(),
        }
        assert_eq!(whole(&fake, walled), "w0");
        no_confirmed_write_is_lost(&fake, walled);
    }
}

/// The same on every server at once: then nobody answers, and that says nothing about any of them.
#[tokio::test(start_paused = true)]
async fn a_firewall_on_every_server_costs_none_its_power() {
    let (fake, dir) = (watched_cluster(), state_dir());
    let story = async {
        sleep(Duration::from_secs(8)).await;
        fake.state().walled = ["w0", "w1"].map(Into::into).into();
        sleep(Duration::from_secs(60)).await;
        assert!(fake.state().powered_off.is_empty());
        fake.state().pull_the_plug("w0");
        sleep(Duration::from_secs(40)).await;
    };
    tokio::select! {
        () = story => {}
        _ = strictly(&fake, dir.path(), 0, Duration::from_secs(1000)) => unreachable!(),
    }
    assert_eq!(whole(&fake, ""), "w1");
    no_confirmed_write_is_lost(&fake, "");
}

/// A server can stay off for days, and its power controller is a small computer.
#[tokio::test(start_paused = true)]
async fn the_power_switch_of_a_server_that_stays_off_is_seldom_asked() {
    let (fake, dir) = (watched_cluster(), state_dir());
    let story = async {
        sleep(Duration::from_secs(8)).await;
        fake.state().pull_the_plug("w0");
        sleep(Duration::from_secs(20)).await;
        let before = fake.state().asked_the_switch;
        sleep(Duration::from_secs(60)).await;
        let asked = fake.state().asked_the_switch - before;
        assert!((10..=13).contains(&asked), "{asked} times in a minute");
        // It is still seen at once when it is back, and when it is lost again right after that.
        fake.state().power_on("w0");
        sleep(Duration::from_secs(1)).await;
        fake.state().pull_the_plug("w1");
        sleep(Duration::from_secs(2)).await;
        assert_eq!(running(&fake), "w0");
        fake.state().power_on("w1");
        sleep(Duration::from_secs(20)).await;
    };
    tokio::select! {
        () = story => {}
        _ = strictly(&fake, dir.path(), 0, Duration::from_secs(1000)) => unreachable!(),
    }
    assert_eq!(whole(&fake, ""), "w0");
    no_confirmed_write_is_lost(&fake, "");
}

/// The second worker dies while the first one is still off, so virtax still lists the first old copy. The machine is
/// protected again at once, not only when that record is gone.
#[tokio::test(start_paused = true)]
async fn a_second_failure_leaves_the_machine_protected() {
    // All of this is over before virtax notices the first failure.
    for apart in [2, 4, 5] {
        let (fake, dir) = (watched_cluster(), state_dir());
        fake.state().add_worker("w2", 4096);
        fake.state().workers.get_mut("w2").unwrap().address = Some("w2".into());
        let story = async {
            sleep(Duration::from_secs(8)).await;
            fake.state().pull_the_plug("w0");
            sleep(Duration::from_secs(apart)).await;
            let first = running(&fake);
            fake.state().pull_the_plug(&first);
            sleep(Duration::from_secs(4)).await;
            assert_eq!(fake.state().named("shop").len(), 3, "both old records are still there");
            let second = running(&fake);
            let before = newest(&fake);
            sleep(Duration::from_secs(5)).await;
            assert_ne!(newest(&fake), before, "no new snapshot, {apart} s apart");
            let setting = setting_with(&fake, dir.path(), Duration::from_secs(2), true);
            let status = Status::read(&fake, &setting.config).await.unwrap();
            let [shop] = &status.machines[..] else { panic!("{:?}", status.machines) };
            assert_eq!(shop.state, State::Protected);
            assert!(status.no_replies.is_none());
            for worker in ["w0", first.as_str()] {
                fake.state().power_on(worker);
            }
            sleep(Duration::from_secs(20)).await;
            assert_eq!(running(&fake), second);
        };
        tokio::select! {
            () = story => {}
            _ = strictly(&fake, dir.path(), 0, Duration::from_secs(1000)) => unreachable!(),
        }
        whole(&fake, "both are back");
        assert!(recoveries(dir.path()).iter().all(|one| one.result == Outcome::Done && !one.left_behind));
        no_confirmed_write_is_lost(&fake, "");
    }
}

/// The worker with the only copy that runs.
fn running(fake: &Fake) -> String {
    let state = fake.state();
    let [worker] = state.executing.values().collect::<Vec<_>>()[..] else { panic!("{:?}", state.executing) };
    worker.clone()
}

fn newest(fake: &Fake) -> Option<String> {
    usable(fake.state().points.values().cloned().collect()).first().map(|point| point.id.clone())
}
