//! A pause of virtax's worker program. The old copy runs on and takes writes, until Lifeline turns its worker off.

use resurgo_quorum::history::Answer;
use resurgo_quorum::judge::Outcome::{NotRun, Pass};
use resurgo_quorum::keep::{Folder, load};
use resurgo_quorum::run::plan::{Fault, Plan};
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, RUN};
use crate::judged::outcomes;

fn cluster(flaw: Flaw) -> Cluster {
    let mut cluster = Cluster::new(flaw);
    cluster.plan = Plan { fault: Fault::Pause, ..Cluster::plan() };
    cluster
}

#[test]
fn a_good_recovery_passes_and_tells_all_that_is_lost() {
    let cluster = cluster(Flaw::None);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(judged.passed, "{judged:#?}");
    cluster.assert_clean();
    let (evidence, now) = (load(&cluster.saved()).unwrap().evidence, cluster.now());
    let off = evidence.power_off_ns.unwrap();
    assert!(evidence.fault_ns + 300_000_000 < now.cut_ns, "the power went off with the program");
    assert!(now.cut_ns < off && off < now.taken_over_ns, "{off}: {} and {}", now.cut_ns, now.taken_over_ns);
    // The old copy went on confirming, and nothing of that is in a snapshot.
    let confirmed = evidence.calls.iter().filter(|call| matches!(call.answer, Answer::Confirmed { .. }));
    let last = confirmed.filter(|call| call.end_ns < now.cut_ns).map(|call| call.end_ns).max().unwrap();
    assert!(last > evidence.fault_ns + 200_000_000, "the old copy stopped with the program");
    let (lost, since_fault) = (judged.numbers.data_lost_ms.unwrap(), (last - evidence.fault_ns) / 1_000_000);
    assert!(lost > since_fault, "{lost} ms are lost, but {since_fault} ms after the fault are gone too");
    drop(now);
    let shown = resurgo_report::one(&cluster.quorum.root, RUN, resurgo_report::CODE_FREEZE.parse().unwrap()).unwrap();
    let screen = shown.screen(false);
    assert!(screen.contains("virtax's worker program is frozen on worker-0"), "{screen}");
}

/// The old copy takes writes for a long time after its last snapshot, and the proxy may confirm none of them.
#[test]
fn strict_mode_loses_nothing_in_a_pause() {
    let mut cluster = cluster(Flaw::None);
    cluster.plan = Plan { fault: Fault::Pause, ..Cluster::strict_plan() };
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass; 5], "{judged:#?}");
    assert!(judged.passed && judged.numbers.data_lost_ms == Some(0), "{judged:#?}");
    cluster.assert_clean();
}

#[test]
fn a_program_that_cannot_be_frozen_ends_the_run() {
    let cluster = cluster(Flaw::ProgramRunsOn);
    let said = format!("{:#}", cluster.run().unwrap_err());
    let why = "`pause on worker-0` failed with code 1: the pause of worker-0 is off, and not on";
    assert_eq!(said, format!("run {RUN} broke off, so it has no verdict: {why}"));
    assert_eq!(cluster.saved().read(Folder::SUMMARY).unwrap(), None);
    cluster.assert_clean();
}

/// The worst moment is while the program is frozen, and the worker still on. Dropping the whole run is as if Quorum was
/// gone.
#[test]
fn a_run_whose_quorum_was_killed_is_cleaned_up_later() {
    let cluster = cluster(Flaw::LifelineSleeps);
    let runtime = Runtime::new().unwrap();
    runtime.block_on(async {
        tokio::select! {
            _ = cluster.quorum.run(&cluster.plan, std::future::pending()) => panic!("the run ended first"),
            () = cluster.once(|now| now.frozen) => {}
        }
    });
    assert!(cluster.now().frozen && cluster.now().is_on("worker-0"));
    runtime.block_on(cluster.quorum.clean(RUN)).unwrap();
    cluster.assert_clean();
}

#[test]
fn a_run_that_is_stopped_by_hand_lets_the_program_go_on() {
    let cluster = cluster(Flaw::LifelineSleeps);
    let said = format!("{:#}", cluster.run_until(cluster.once(|now| now.frozen)).unwrap_err());
    assert!(said.ends_with("it was stopped by hand"), "{said}");
    cluster.assert_clean();
}
