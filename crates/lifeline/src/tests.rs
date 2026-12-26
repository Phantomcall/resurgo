//! Lifeline against the fake cluster. Time is simulated, so minutes pass at once.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::sleep;

use crate::cluster::*;
use crate::config::Config;
use crate::engine::{Engine, Request, requested};
use crate::fake::{Fake, Kill, State};
use crate::journal::{Journal, Outcome, Recovery, Step};
use crate::recover::{Context, usable};

type Setting = Arc<Context<Fake, Fake>>;

fn setting(fake: &Fake, dir: &Path) -> Setting {
    let config = Config {
        snapshot_every: Duration::from_secs(5),
        keep_ready: 3,
        confirm_after: Duration::from_secs(2),
        strict: false,
        state_dir: dir.into(),
        status_listen: String::new(),
        power: BTreeMap::new(),
    };
    let journal = Journal::open(dir).unwrap();
    Arc::new(Context { cluster: fake.clone(), power: fake.clone(), journal, config, fencing: Default::default() })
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
    let engine = Engine::start(setting(fake, dir)).unwrap();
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

/// There is exactly one `shop`, it runs on `worker`, and names and ports lead to it.
fn assert_whole(fake: &Fake, worker: &str, context: &str) {
    let state = fake.state();
    let [shop] = state.named("shop")[..] else { panic!("{context}: {:?}", state.named("shop")) };
    assert_eq!(shop.phase, Phase::Running, "{context}");
    assert_eq!(state.executing, BTreeMap::from([(shop.id.clone(), worker.to_owned())]), "{context}");
    assert_eq!(state.routes["port-shop"], shop.id, "{context}");
    assert_eq!(shop.nets[0].names, ["shop"], "{context}");
    assert_eq!((shop.labels["team"].as_str(), shop.tags.len()), ("shop", 1), "{context}");
    assert!(shop.is_protected(), "{context}");
    assert_eq!(state.breaches, [""; 0], "{context}");
}

#[tokio::test(start_paused = true)]
async fn a_dead_workers_machine_comes_back_from_its_newest_ready_point() {
    let (fake, old, points) = cluster();
    let dir = tempfile::tempdir().unwrap();
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;

    assert_whole(&fake, "w1", "");
    assert!(!fake.state().machines.contains_key(&old), "the old record is gone");
    let [recovery] = &recoveries(dir.path())[..] else { panic!("one recovery") };
    assert_eq!(recovery.result, Outcome::Done);
    assert_eq!(recovery.point.as_ref(), points.last());
    let steps: Vec<_> = recovery.steps.iter().map(|step| step.step.name()).collect();
    assert_eq!(steps, ["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting", "done"]);
}

/// L9, and more: Lifeline is killed at every single call, both before and after the call takes effect. The kills are
/// shared out over threads, each with a simulated clock of its own.
#[test]
fn a_killed_lifeline_finishes_with_one_copy() {
    const THREADS: usize = 6;
    let share = |thread: usize, after_effect: bool| {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build().unwrap();
        runtime.block_on(async {
            let mut killed_in = BTreeSet::new();
            for at in (thread..).step_by(THREADS) {
                match kill_and_restart(Kill { at, after_effect }).await {
                    Some(step) => killed_in.insert(step),
                    None => break,
                };
            }
            killed_in
        })
    };
    let killed_in: BTreeSet<Step> = std::thread::scope(|scope| {
        let shares = [false, true].map(|after| (0..THREADS).map(move |thread| (thread, after)));
        let threads: Vec<_> =
            shares.into_iter().flatten().map(|(thread, after)| scope.spawn(move || share(thread, after))).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    // Suspected is saved and left without a call in between.
    for step in [Step::Fencing, Step::Choosing, Step::Retiring, Step::Restoring, Step::Rerouting] {
        assert!(killed_in.contains(&step), "never killed in {}", step.name());
    }
}

/// Answers the step it was killed in, or none when the recovery was over by then.
async fn kill_and_restart(kill: Kill) -> Option<Step> {
    let (fake, old, _) = cluster();
    let dir = tempfile::tempdir().unwrap();
    // The machine runs on behind a cut network, so a power-off that was skipped would show.
    fake.state().seem_dead("w0");
    fake.kill_at(Some(kill));
    lifeline(&fake, dir.path(), 60).await;
    let before = recoveries(dir.path());

    fake.kill_at(None);
    lifeline(&fake, dir.path(), 60).await;
    assert_whole(&fake, "w1", &format!("{kill:?}"));
    assert!(!fake.state().machines.contains_key(&old), "{kill:?}");
    assert_eq!(recoveries(dir.path()).len(), 1, "{kill:?}");
    match before.first() {
        Some(one) if one.result == Outcome::Done => None,
        Some(one) => Some(one.step()),
        None => Some(Step::Suspected),
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_restored_without_a_confirmed_power_off() {
    let (fake, old, _) = cluster();
    let dir = tempfile::tempdir().unwrap();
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
    assert_whole(&fake, "w0", "");
}

#[tokio::test(start_paused = true)]
async fn an_older_point_is_used_when_the_newest_does_not_start() {
    let (fake, _, points) = cluster();
    let dir = tempfile::tempdir().unwrap();
    fake.state().broken_points.insert(points[2].clone());
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 60).await;
    assert_whole(&fake, "w1", "");
    let recovery = &recoveries(dir.path())[0];
    assert_eq!((recovery.point.as_ref(), &recovery.tried), (points.get(1), &vec![points[2].clone()]));
}

#[tokio::test(start_paused = true)]
async fn three_broken_points_are_the_end() {
    let (fake, _, points) = cluster();
    let dir = tempfile::tempdir().unwrap();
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
    let dir = tempfile::tempdir().unwrap();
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

/// Q8: the second worker is cut off while the machine starts there, with the copy running on it.
#[tokio::test(start_paused = true)]
async fn a_second_failure_during_the_recovery_leaves_one_copy() {
    let (fake, _, points) = cluster();
    let dir = tempfile::tempdir().unwrap();
    {
        let mut state = fake.state();
        state.add_worker("w2", 1024);
        state.traps.insert("w1".into());
        state.cut_power("w0");
    }
    lifeline(&fake, dir.path(), 120).await;
    assert_whole(&fake, "w2", "");
    assert!(fake.state().powered_off.contains("w1"), "the second worker was powered off too");
    assert_eq!(recoveries(dir.path())[0].point.as_ref(), points.last(), "the point was not to blame");
}

#[tokio::test(start_paused = true)]
async fn a_silent_service_is_an_alert_and_keeps_the_good_points() {
    let (fake, _, points) = cluster();
    let dir = tempfile::tempdir().unwrap();
    fake.state().nothing_listens = true;
    fake.state().cut_power("w0");
    lifeline(&fake, dir.path(), 200).await;
    let all = recoveries(dir.path());
    assert_eq!((all.len(), all[0].result, all[0].step()), (1, Outcome::Failed, Step::Rerouting));
    assert!(points.iter().all(|point| fake.state().points.contains_key(point)));

    fake.state().nothing_listens = false;
    ask(dir.path(), "r1", "shop", Some(&points[0]));
    lifeline(&fake, dir.path(), 60).await;
    assert_whole(&fake, "w1", "after a restore by hand");
    assert_eq!(recoveries(dir.path())[1].point.as_ref(), points.first());
}

#[tokio::test(start_paused = true)]
async fn protection_follows_the_label_and_keeps_three_points() {
    let (fake, shop, old) = cluster();
    let dir = tempfile::tempdir().unwrap();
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
    let dir = tempfile::tempdir().unwrap();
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
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::start(setting(&fake, dir.path())).unwrap();
    let running = tokio::spawn(engine.run());
    sleep(Duration::from_secs(30)).await;
    fake.state().cut_power("w0");
    sleep(Duration::from_secs(20)).await;
    assert_whole(&fake, "w1", "first");
    {
        // The old worker is repaired. Its machine must not come back with it.
        let mut state = fake.state();
        state.workers.get_mut("w0").unwrap().alive = true;
        state.powered_off.remove("w0");
    }
    sleep(Duration::from_secs(20)).await;
    fake.state().cut_power("w1");
    sleep(Duration::from_secs(20)).await;
    assert_whole(&fake, "w0", "second");
    running.abort();
    let all = recoveries(dir.path());
    assert_eq!(all.iter().map(|one| one.id.as_str()).collect::<Vec<_>>(), ["rec_0001", "rec_0002"]);
    assert_ne!(all[0].point, all[1].point, "the second used a point of the new copy");
}

#[tokio::test(start_paused = true)]
async fn a_restore_by_hand_replaces_a_running_machine() {
    let (fake, old, points) = cluster();
    let dir = tempfile::tempdir().unwrap();
    // A wrong point must not cost the running copy.
    ask(dir.path(), "r1", "shop", Some("pnt_wrong"));
    lifeline(&fake, dir.path(), 20).await;
    assert_whole(&fake, "w0", "after the wrong point");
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
    let on = fake.state().named("shop")[0].worker.clone().unwrap();
    assert_whole(&fake, &on, "after the restore");
}

/// The worker looks alive when it is asked to stop the machine, but the order never arrives.
#[tokio::test(start_paused = true)]
async fn a_restore_by_hand_does_not_trust_a_worker_that_then_goes_silent() {
    let (fake, old, _) = cluster();
    let dir = tempfile::tempdir().unwrap();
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
    assert_whole(&fake, "w1", "");
}

#[tokio::test(start_paused = true)]
async fn two_machines_with_one_name_are_not_protected() {
    let (fake, ..) = cluster();
    let dir = tempfile::tempdir().unwrap();
    fake.state().add_machine("shop", "w1");
    lifeline(&fake, dir.path(), 30).await;
    assert_eq!(fake.state().captures, 0);
}
