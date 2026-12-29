//! The harder cases: a second thing goes wrong in the middle of the recovery.

use std::time::Duration;

use resurgo_quorum::judge::Outcome::{Fail, NotRun, Pass};
use resurgo_quorum::keep::{Folder, Moments, load};
use resurgo_quorum::run::harder::{Event, Moment, Second};
use resurgo_quorum::run::plan::{Fault, Plan};
use resurgo_quorum::run::shown;
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, RUN};
use crate::judged::outcomes;

fn cluster(flaw: Flaw, fault: Fault, event: Event, once: Moment, after_ms: u64) -> Cluster {
    let mut cluster = Cluster::new(flaw);
    if event == Event::OldWorkerReturns {
        // So that Lifeline sees that the worker is dead, and a slow computer is in time all the same.
        cluster.now().confirm = Duration::from_millis(800);
    }
    cluster.plan = Plan { fault, second: Some(Second { event, once, after_ms }), ..Cluster::plan() };
    cluster
}

fn lifeline_dies(flaw: Flaw, once: Moment) -> Cluster {
    cluster(flaw, Fault::Power, Event::LifelineDies, once, 50)
}

fn new_worker_dies(flaw: Flaw) -> Cluster {
    cluster(flaw, Fault::Power, Event::NewWorkerDies, Moment::Restoring, 50).without_other_machines()
}

fn old_worker_returns(flaw: Flaw, fault: Fault) -> Cluster {
    cluster(flaw, fault, Event::OldWorkerReturns, Moment::Suspected, 500)
}

fn moments(cluster: &Cluster) -> Moments {
    serde_json::from_str(&cluster.saved().read(Folder::MOMENTS).unwrap().unwrap()).unwrap()
}

/// The steps of Lifeline's record, with how many of them came before the second event.
fn steps(cluster: &Cluster) -> (Vec<String>, usize) {
    let record: serde_json::Value =
        serde_json::from_str(&cluster.saved().read(Folder::RECOVERY).unwrap().unwrap()).unwrap();
    let steps = record["steps"].as_array().unwrap();
    let second_ns = i128::from(moments(cluster).second_ns.unwrap());
    let at = |step: &serde_json::Value| step["at"].as_str().unwrap().parse::<jiff::Timestamp>().unwrap();
    let before = steps.iter().filter(|step| at(step).as_nanosecond() < second_ns).count();
    (steps.iter().map(|step| step["step"].as_str().unwrap().to_owned()).collect(), before)
}

const STEPS: [&str; 7] = ["suspected", "fencing", "choosing", "retiring", "restoring", "rerouting", "done"];

/// The next Lifeline finishes what the first one began. `before` is how many steps that was.
fn goes_on(once: Moment, before: usize) {
    let cluster = lifeline_dies(Flaw::None, once);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(judged.passed, "{judged:#?}");
    assert_eq!(steps(&cluster), (STEPS.map(str::to_owned).to_vec(), before));
    let log = cluster.saved().read(Folder::LIFELINE_LOG).unwrap().unwrap();
    assert_eq!(log.matches("a careless line").count(), 2, "it was not started twice: {log}");
    cluster.assert_clean();
}

#[test]
fn a_lifeline_that_dies_while_it_restores_goes_on() {
    goes_on(Moment::Restoring, 5);
}

#[test]
fn a_lifeline_that_dies_while_it_reroutes_goes_on() {
    goes_on(Moment::Rerouting, 6);
}

/// Both are on the worker that never failed, so only a look into its kernel shows it.
#[test]
fn a_lifeline_that_starts_two_copies_is_found_out() {
    let cluster = lifeline_dies(Flaw::LifelineStartsTwo, Moment::Restoring);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Fail, Pass, NotRun], "{judged:#?}");
    assert_eq!(judged.promises[2].reason, "2 copies of the machine run.");
    assert!(!judged.passed);
    cluster.assert_clean();
}

#[test]
fn without_any_worker_the_recovery_waits_for_one() {
    let cluster = new_worker_dies(Flaw::None);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, NotRun, NotRun], "{judged:#?}");
    assert!(judged.promises[3].reason.starts_with("Both workers were off"), "{judged:#?}");
    assert!(judged.passed, "nobody can keep promise 4 without a worker: {judged:#?}");
    assert_eq!(steps(&cluster), (STEPS.map(str::to_owned).to_vec(), 5));
    // The last earlier copy is the one that was starting on worker-1, and that is the worker that Quorum looked at.
    let (moments, now) = (moments(&cluster), cluster.now());
    assert_eq!((moments.power_off_ns, now.cut.as_str()), (moments.second_ns, "worker-1"));
    assert!(now.cut_ns < moments.power_off_ns.unwrap() && moments.power_off_ns.unwrap() < now.taken_over_ns);
    let returned = moments.returned.unwrap();
    assert_eq!((returned.machines, returned.copies), (0, Some(1)));
    drop(now);
    cluster.assert_clean();

    let place = cluster.saved().place(&cluster.quorum.root);
    let screen = shown::screen(&cluster.plan, &judged, &place);
    // Where a line is broken doesn't matter.
    let words = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    for part in [
        "the power of worker-0 is cut, and then the new worker dies",
        "4. Automatic return  not judged: Both workers were off",
        "PASSED: every promise that could be judged was kept.",
        "results/manual-harder-cases/r-20261228-150000",
    ] {
        assert!(words(&screen).contains(&words(part)), "{part:?} is not in: {screen}");
    }
    assert!(screen.lines().all(|line| line.chars().count() <= 80), "{screen}");
}

#[test]
fn a_new_worker_that_comes_back_with_its_copy_is_found_out() {
    let cluster = new_worker_dies(Flaw::OldCopyReturns);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged)[2], Fail, "{judged:#?}");
    let said = "The old worker came back running 1 machine, so there is more than one copy.";
    assert_eq!(judged.promises[2].reason, said);
    cluster.assert_clean();
}

/// Virtax hears from a worker only some seconds after its network works again. So Lifeline cuts its power, although the
/// old copy takes writes again.
#[test]
fn a_worker_that_is_back_too_late_loses_its_power() {
    let cluster = old_worker_returns(Flaw::None, Fault::Network);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(judged.passed, "{judged:#?}");
    let moments = moments(&cluster);
    assert!(moments.fault_ns < moments.second_ns && moments.second_ns < moments.power_off_ns, "{moments:?}");
    assert!(!load(&cluster.saved()).unwrap().evidence.called_off);
    cluster.assert_clean();
}

/// Virtax hears at once from a program that goes on. So it was a false alarm, and the old copy goes on too.
#[test]
fn a_worker_that_is_back_in_time_goes_on() {
    let cluster = old_worker_returns(Flaw::None, Fault::Pause);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(judged.passed && judged.numbers.data_lost_ms == Some(0), "{judged:#?}");
    assert!(judged.promises[2].reason.starts_with("Nothing was restored, and the old copy is the only one."));
    let evidence = load(&cluster.saved()).unwrap().evidence;
    assert_eq!((evidence.called_off, evidence.power_off_ns, evidence.returned.unwrap().machines), (true, None, 1));
    cluster.assert_clean();
}

/// The old copy goes on just the same, and nothing is lost. But that is no merit of Lifeline's.
#[test]
fn a_lifeline_that_calls_nothing_off_never_passes() {
    for (flaw, happened) in [(Flaw::LifelineSleeps, false), (Flaw::LifelineCrashes, true)] {
        let cluster = old_worker_returns(flaw, Fault::Pause);
        let judged = cluster.run().unwrap();
        // One that crashes suspects the worker first. The other one never notices anything.
        assert_eq!(moments(&cluster).second_ns.is_some(), happened, "{flaw:?}");
        // A real run watches for longer than the 30 seconds of promise 4, and then that one fails.
        assert_eq!(outcomes(&judged), [NotRun; 5], "{flaw:?}: {judged:#?}");
        assert!(!judged.passed, "{flaw:?}: {judged:#?}");
        cluster.assert_clean();
    }
}

/// It restores a snapshot although the old copy is back, and doesn't cut its power. That is no recovery that was called
/// off.
#[test]
fn a_new_copy_beside_the_old_one_is_found_out() {
    let cluster = old_worker_returns(Flaw::LifelineLeavesThePowerOn, Fault::Pause);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged)[2], Fail, "{judged:#?}");
    let said = "The old worker still runs 1 machine, but a new copy was started. Its power was never off.";
    assert_eq!(judged.promises[2].reason, said);
    cluster.assert_clean();
}

fn strict_loses_nothing(fault: Fault, event: Event, once: Moment) {
    let mut cluster = cluster(Flaw::None, fault, event, once, if once == Moment::Suspected { 500 } else { 50 });
    cluster.plan = Plan { fault, second: cluster.plan.second, ..Cluster::strict_plan() };
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass; 5], "{judged:#?}");
    assert!(judged.passed && judged.numbers.data_lost_ms == Some(0), "{judged:#?}");
    cluster.assert_clean();
}

#[test]
fn strict_mode_loses_nothing_when_lifeline_dies() {
    strict_loses_nothing(Fault::Power, Event::LifelineDies, Moment::Restoring);
}

#[test]
fn strict_mode_loses_nothing_when_the_old_worker_is_back_too_late() {
    strict_loses_nothing(Fault::Network, Event::OldWorkerReturns, Moment::Suspected);
}

#[test]
fn strict_mode_loses_nothing_when_the_old_worker_is_back_in_time() {
    strict_loses_nothing(Fault::Pause, Event::OldWorkerReturns, Moment::Suspected);
}

/// Then the second event has no moment. It didn't happen, so it is no excuse for anything.
#[test]
fn a_lifeline_that_does_nothing_never_passes() {
    let cluster = new_worker_dies(Flaw::LifelineSleeps);
    let judged = cluster.run().unwrap();
    assert_eq!(moments(&cluster).second_ns, None);
    assert!(!judged.passed, "{judged:#?}");
    assert!(judged.promises[3].reason.starts_with("There was no good answer"), "{judged:#?}");
    cluster.assert_clean();
}

/// A run in which the recovery was over already would pass, and prove nothing about the second event.
fn is_too_late(fault: Fault, event: Event, once: Moment, why: &str) {
    let cluster = cluster(Flaw::None, fault, event, once, 4_000).without_other_machines();
    let said = format!("{:#}", cluster.run().unwrap_err());
    let late = format!("the second event came too late: {why}. So this run proves nothing about it");
    assert!(said.contains(&late) && said.ends_with("Next: try again with another --seed"), "{said}");
    assert_eq!(cluster.saved().read(Folder::SUMMARY).unwrap(), None);
    cluster.assert_clean();
}

const OVER: &str = "the recovery was over already";
const CUT: &str = "Lifeline had cut the power of worker-0 already";

#[test]
fn a_lifeline_that_was_done_already_proves_nothing() {
    is_too_late(Fault::Power, Event::LifelineDies, Moment::Rerouting, OVER);
}

#[test]
fn a_new_worker_that_dies_after_the_recovery_proves_nothing() {
    is_too_late(Fault::Power, Event::NewWorkerDies, Moment::Restoring, OVER);
}

#[test]
fn a_connected_worker_without_power_proves_nothing() {
    is_too_late(Fault::Network, Event::OldWorkerReturns, Moment::Suspected, CUT);
}

#[test]
fn a_paused_worker_without_power_proves_nothing() {
    is_too_late(Fault::Pause, Event::OldWorkerReturns, Moment::Suspected, CUT);
}

/// Quorum had given up on the second event, and then Lifeline got done after all. That is an ordinary run.
#[test]
fn a_recovery_that_was_done_without_the_event_proves_nothing() {
    let mut cluster = lifeline_dies(Flaw::None, Moment::Restoring);
    cluster.quorum.limits.recovery = Duration::from_secs(3);
    cluster.now().confirm = Duration::from_secs(3);
    let said = format!("{:#}", cluster.run().unwrap_err());
    assert!(said.contains("the second event came too late: the recovery was done without it"), "{said}");
    assert_eq!(cluster.saved().read(Folder::SUMMARY).unwrap(), None);
    cluster.assert_clean();
}

/// The worst moment is while both workers are off.
#[test]
fn a_run_that_is_stopped_by_hand_turns_both_workers_on() {
    let cluster = new_worker_dies(Flaw::None);
    let both_are_off = cluster.once(|now| !now.is_on("worker-0") && !now.is_on("worker-1"));
    let said = format!("{:#}", cluster.run_until(both_are_off).unwrap_err());
    assert!(said.ends_with("it was stopped by hand"), "{said}");
    cluster.assert_clean();
}

/// Dropping the whole run is as if Quorum was gone.
#[test]
fn a_run_whose_quorum_was_killed_is_cleaned_up_later() {
    let cluster = new_worker_dies(Flaw::None);
    let runtime = Runtime::new().unwrap();
    runtime.block_on(async {
        tokio::select! {
            _ = cluster.quorum.run(&cluster.plan, std::future::pending()) => panic!("the run ended first"),
            () = cluster.once(|now| !now.is_on("worker-0") && !now.is_on("worker-1")) => {}
        }
    });
    assert!(!cluster.now().is_on("worker-0") && !cluster.now().is_on("worker-1"));
    runtime.block_on(cluster.quorum.clean(RUN)).unwrap();
    cluster.assert_clean();
}

/// These runs must never be counted, so the report must not even find them.
#[test]
fn the_report_never_sees_one() {
    let cluster = lifeline_dies(Flaw::LifelineSleeps, Moment::Restoring);
    cluster.run().unwrap();
    let root = &cluster.quorum.root;
    assert!(root.join("results/manual-harder-cases").join(RUN).join(Folder::SUMMARY).is_file());
    assert!(!root.join("results").join(RUN).exists());
    assert!(resurgo_report::one(root, RUN, resurgo_report::CODE_FREEZE.parse().unwrap()).is_err());
}
