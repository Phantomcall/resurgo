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
use crate::engine::{Engine, Request, new_recovery, requested};
use crate::fake::{Fake, Plan, State, Trouble};
use crate::journal::{Journal, Outcome, Recovery, Step, StepAt};
use crate::recover::{Context, usable};

type Setting = Arc<Context<Fake, Fake>>;

fn setting(fake: &Fake, dir: &Path) -> Setting {
    setting_with(fake, dir, Duration::from_secs(2))
}

fn setting_with(fake: &Fake, dir: &Path, confirm_after: Duration) -> Setting {
    let config = Config {
        snapshot_every: Duration::from_secs(5),
        keep_ready: 3,
        confirm_after,
        strict: false,
        state_dir: dir.into(),
        status_listen: String::new(),
        power: BTreeMap::new(),
    };
    let journal = Journal::open(dir).unwrap();
    Arc::new(Context {
        cluster: fake.clone(),
        power: fake.clone(),
        journal,
        config,
        started: Instant::now(),
        fencing: Default::default(),
    })
}

/// Two workers, and the machine `shop` on the first with three ready points and one unfinished.
fn cluster() -> (Fake, String, Vec<String>) {
    let mut state = State::default();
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
    let setting = setting_with(fake, dir, Duration::from_millis(500));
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
    let next = AtomicUsize::new(0);
    let work = || {
        let _stop = StopAll(&next, cases.len());
        let mut killed_in = BTreeSet::new();
        while let Some(&(scene, plan)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
            killed_in.extend(simulated(survive(scene, plan)));
        }
        killed_in
    };
    let killed_in: BTreeSet<Step> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..6).map(|_| scope.spawn(work)).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    println!("{} cases", cases.len());
    for step in [Step::Fencing, Step::Choosing, Step::Retiring, Step::Restoring, Step::Rerouting] {
        assert!(killed_in.contains(&step), "never killed in {}", step.name());
    }
}

/// Answers the step that Lifeline was killed in, if it was.
async fn survive(scene: Scene, plan: Plan) -> Option<Step> {
    let (fake, old, points, dir) = scene.set();
    fake.plan(Some(plan));
    see_it_through(&fake, dir.path(), Duration::from_secs(1), 6).await;
    let mut killed_in = None;
    if plan.trouble == Trouble::Kill {
        killed_in = Some(recoveries(dir.path())[0].step());
        fake.plan(None);
        see_it_through(&fake, dir.path(), Duration::from_secs(1), 6).await;
    }

    let context = format!("{scene:?}, {plan:?}");
    whole(&fake, &context);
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
        machine.labels.insert(RECOVERY.into(), "rec_0001".into());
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
    assert_eq!(all.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["rec_0001", "rec_0002"]);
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
