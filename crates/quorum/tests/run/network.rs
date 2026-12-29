//! A network cut. The old copy runs on where nobody can reach it, until Lifeline turns its worker off.

use resurgo_quorum::judge::Outcome;
use resurgo_quorum::judge::Outcome::{NotRun, Pass};
use resurgo_quorum::keep::{Folder, load};
use resurgo_quorum::run::plan::{Fault, Plan};
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, RUN};
use crate::judged::outcomes;

fn cluster(flaw: Flaw) -> Cluster {
    let mut cluster = Cluster::new(flaw);
    cluster.plan = Plan { fault: Fault::Network, ..Cluster::plan() };
    cluster
}

#[test]
fn a_good_recovery_passes() {
    let cluster = cluster(Flaw::None);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(judged.passed, "{judged:#?}");
    cluster.assert_clean();
    // Lifeline cut the power long after the fault, and Quorum saw it before the new copy could answer.
    let (evidence, now) = (load(&cluster.saved()).unwrap().evidence, cluster.now());
    let off = evidence.power_off_ns.unwrap();
    assert!(evidence.fault_ns + 300_000_000 < now.cut_ns, "the power went off with the network");
    assert!(
        now.cut_ns < off && off < now.taken_over_ns,
        "{off} is not between {} and {}",
        now.cut_ns,
        now.taken_over_ns
    );
    drop(now);
    let shown = resurgo_report::one(&cluster.quorum.root, RUN, resurgo_report::CODE_FREEZE.parse().unwrap()).unwrap();
    let screen = shown.screen(false);
    assert!(screen.contains("a network cut") && screen.contains("worker-0 is cut off from the network"), "{screen}");
}

/// Two copies run then, and only the old worker's kernel knows it.
#[test]
fn a_lifeline_that_leaves_the_power_on_is_found_out() {
    let cluster = cluster(Flaw::LifelineLeavesThePowerOn);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged)[2], Outcome::Fail, "{judged:#?}");
    let said = "The old worker still runs 1 machine, but a new copy was started. Its power was never off.";
    assert_eq!(judged.promises[2].reason, said);
    assert_eq!(load(&cluster.saved()).unwrap().evidence.power_off_ns, None);
    cluster.assert_clean();
}

/// Two copies run for half a second. In strict mode nothing is lost by it, so only the times show it.
#[test]
fn a_lifeline_that_cuts_the_power_late_is_found_out() {
    for plan in [Cluster::plan(), Cluster::strict_plan()] {
        let mut cluster = cluster(Flaw::LifelineCutsThePowerLate);
        cluster.plan = Plan { fault: Fault::Network, ..plan };
        let judged = cluster.run().unwrap();
        assert_eq!(outcomes(&judged)[2], Outcome::Fail, "{judged:#?}");
        let said = "Lifeline started a new copy while the old worker was on";
        assert!(judged.promises[2].reason.starts_with(said), "{judged:#?}");
        cluster.assert_clean();
    }
}

/// The new copy takes writes long before that answer comes. They must not count as the old one's.
#[test]
fn one_slow_answer_about_the_power_fails_no_good_run() {
    let cluster = cluster(Flaw::PowerAnswersLate);
    let judged = cluster.run().unwrap();
    assert!(judged.passed, "{judged:#?}");
    assert!(!cluster.now().late, "no answer was slow");
    cluster.assert_clean();
}

/// Nobody turned the old worker off, so its machine is still there. But that is one copy, and not two.
#[test]
fn without_a_recovery_there_is_only_the_old_copy() {
    let cluster = cluster(Flaw::LifelineSleeps);
    let judged = cluster.run().unwrap();
    assert!(!judged.passed);
    let said = "The power-off was never confirmed, so nothing shows when the old copy ended.";
    assert_eq!((judged.promises[2].outcome, judged.promises[2].reason.as_str()), (NotRun, said), "{judged:#?}");
    cluster.assert_clean();
}

#[test]
fn a_link_that_cannot_be_cut_ends_the_run() {
    let cluster = cluster(Flaw::LinkIsStuck);
    let said = format!("{:#}", cluster.run().unwrap_err());
    let why = "`link down worker-0` failed with code 1: the link of worker-0 is up, and not down";
    assert_eq!(said, format!("run {RUN} broke off, so it has no verdict: {why}"));
    assert_eq!(cluster.saved().read(Folder::SUMMARY).unwrap(), None);
    cluster.assert_clean();
}

/// The worst moment is while the worker is cut off, and still on. Dropping the whole run is as if Quorum was gone.
#[test]
fn a_run_whose_quorum_was_killed_is_cleaned_up_later() {
    let cluster = cluster(Flaw::LifelineSleeps);
    let runtime = Runtime::new().unwrap();
    runtime.block_on(async {
        tokio::select! {
            _ = cluster.quorum.run(&cluster.plan, std::future::pending()) => panic!("the run ended first"),
            () = cluster.once(|now| now.cut_off) => {}
        }
    });
    assert!(cluster.now().cut_off && cluster.now().is_on("worker-0"));
    runtime.block_on(cluster.quorum.clean(RUN)).unwrap();
    cluster.assert_clean();
}

#[test]
fn a_run_that_is_stopped_by_hand_connects_the_worker_again() {
    let cluster = cluster(Flaw::LifelineSleeps);
    let said = format!("{:#}", cluster.run_until(cluster.once(|now| now.cut_off)).unwrap_err());
    assert!(said.ends_with("it was stopped by hand"), "{said}");
    cluster.assert_clean();
}
