//! Measuring what snapshots cost, with the real clients, service and strict proxy. Nothing is broken, and nothing may be
//! left behind.

use std::future::pending;
use std::time::Duration;

use resurgo_quorum::keep::Folder;
use resurgo_quorum::run::cost::Measured;
use resurgo_quorum::run::cost::figures::Figures;
use resurgo_quorum::run::cost::measurement::Case;
use resurgo_quorum::run::cost::saved::saved;
use resurgo_quorum::run::plan::Plan;
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, KEY, RUN};

fn measured(cluster: &Cluster, case: Case) -> Figures {
    let Measured { figures, left } = cluster.measure(case, pending()).unwrap();
    assert_eq!(left, None);
    cluster.assert_clean();
    assert_eq!(cluster.now().cut_ns, 0, "a power cut");
    let figures = figures.unwrap();
    assert_eq!(saved(&cluster.quorum.root).unwrap().first(), Some(&figures), "what is saved is something else");
    assert_eq!((figures.each_second.len(), figures.not_confirmed), (3, 0), "{figures:?}");
    figures
}

#[test]
fn without_resurgo_nobody_takes_snapshots() {
    let cluster = Cluster::new(Flaw::None);
    let figures = measured(&cluster, Case::Without);
    assert_eq!((figures.snapshots, cluster.now().count), (0, 0));
    assert_eq!(cluster.saved().read(Folder::LIFELINE_LOG).unwrap(), None, "Lifeline ran");
}

#[test]
fn with_resurgo_there_are_snapshots() {
    let cluster = Cluster::new(Flaw::None);
    let figures = measured(&cluster, Case::With);
    // One every 0.4 s, and this computer may be busy.
    assert!((3..=8).contains(&figures.snapshots) && figures.snapshot_ms == Some(7), "{figures:?}");
    assert_eq!(cluster.saved().read(Folder::PROXY_LOG).unwrap(), None, "the strict proxy ran");
    let log = cluster.saved().read(Folder::LIFELINE_LOG).unwrap().unwrap();
    assert!(!log.contains(KEY), "{log}");
}

/// The clients write through the proxy, which lets one write through after the other and none during a snapshot.
#[test]
fn in_strict_mode_writes_stop_only_during_a_snapshot() {
    let cluster = Cluster::new(Flaw::None);
    let figures = measured(&cluster, Case::Strict);
    assert!(figures.snapshots >= 1, "{figures:?}");
    // A snapshot takes 0.2 s here.
    assert!(figures.reply_ms.median < 100.0 && figures.reply_ms.longest > 200.0, "{figures:?}");
}

#[test]
fn one_that_is_stopped_by_hand_cleans_up() {
    let cluster = Cluster::new(Flaw::None);
    let writing = cluster.once(|now| now.count > 2);
    let Measured { figures, left } = cluster.measure(Case::With, writing).unwrap();
    assert_eq!(left, None);
    assert_eq!(format!("{:#}", figures.unwrap_err()), format!("measurement {RUN} broke off: it was stopped by hand"));
    let read = |file| cluster.saved().read(file).unwrap();
    assert_eq!(read(Folder::BROKE_OFF).as_deref(), Some("it was stopped by hand\n"));
    assert_eq!(read(Folder::COST), None);
    assert!(saved(&cluster.quorum.root).unwrap().is_empty());
    cluster.assert_clean();
}

/// `quorum clean` has to know it, or it stays in the next run's way. And nobody may replay it: that would cut the power.
#[test]
fn one_whose_quorum_was_killed_can_be_cleaned_up() {
    let cluster = Cluster::new(Flaw::None);
    let (runtime, measurement) = (Runtime::new().unwrap(), Cluster::measurement(Case::With));
    runtime.block_on(async {
        // Dropping it is as if Quorum was gone.
        tokio::select! {
            _ = cluster.quorum.measure(&measurement, pending()) => panic!("it ended first"),
            () = cluster.once(|now| now.count > 0) => {}
        }
    });
    let refused = cluster.measure(Case::Without, pending()).err().expect("the next one began").to_string();
    assert!(refused.ends_with(&format!("Next: target/release/quorum clean {RUN}")), "{refused}");
    let said = Plan::of(&cluster.saved()).unwrap_err().to_string();
    assert!(said.starts_with(&format!("run {RUN} has no plan")), "{said}");

    runtime.block_on(cluster.quorum.clean(RUN)).unwrap();
    cluster.assert_clean();
    let why = cluster.saved().read(Folder::BROKE_OFF).unwrap();
    assert_eq!(why.as_deref(), Some("Quorum ended before the run did\n"));
}

/// What was measured is still true when `quorum clean` comes later.
#[test]
fn a_finished_one_stays_finished() {
    let cluster = Cluster::new(Flaw::None);
    let figures = measured(&cluster, Case::Without);
    Runtime::new().unwrap().block_on(cluster.quorum.clean(RUN)).unwrap();
    assert_eq!(cluster.saved().read(Folder::BROKE_OFF).unwrap(), None);
    assert_eq!(saved(&cluster.quorum.root).unwrap(), [figures]);
}

/// Without a snapshot, it would show what Lifeline costs when it does nothing.
#[test]
fn one_without_snapshots_breaks_off() {
    let mut cluster = Cluster::new(Flaw::SnapshotsAreNeverReady);
    cluster.quorum.limits.snapshot = Duration::from_secs(1);
    let said = format!("{:#}", cluster.measure(Case::With, pending()).unwrap().figures.unwrap_err());
    assert!(said.ends_with("waited 1 s for Lifeline's first snapshot"), "{said}");
    cluster.assert_clean();
}
