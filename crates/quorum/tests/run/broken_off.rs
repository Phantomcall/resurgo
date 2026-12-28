//! Runs that end without a verdict, because something of ours failed or somebody stopped them.

use std::time::Duration;

use resurgo_quorum::keep::Folder;
use resurgo_quorum::run::clean;
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, RUN};

fn assert_no_verdict(cluster: &Cluster, said: &str, why: &str) {
    assert_eq!(said, format!("run {RUN} broke off, so it has no verdict: {why}"));
    assert_eq!(cluster.saved().read(Folder::BROKE_OFF).unwrap(), Some(format!("{why}\n")));
    assert_eq!(cluster.saved().read(Folder::SUMMARY).unwrap(), None);
    cluster.assert_clean();
}

/// Ctrl-C at the worst moment: the worker is off, and Lifeline has begun.
#[test]
fn a_run_that_is_stopped_by_hand_cleans_up() {
    let cluster = Cluster::new(Flaw::None);
    let now = cluster.now.clone();
    let off = async move {
        while now.lock().unwrap().is_on("worker-0") {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    };
    let said = format!("{:#}", cluster.run_until(off).unwrap_err());
    assert_no_verdict(&cluster, &said, "it was stopped by hand");
}

/// Without a snapshot, no recovery is possible, and cutting the power would only show that.
#[test]
fn a_machine_without_a_snapshot_is_not_cut() {
    let mut cluster = Cluster::new(Flaw::SnapshotsAreNeverReady);
    cluster.quorum.limits.snapshot = Duration::from_secs(1);
    let said = format!("{:#}", cluster.run().unwrap_err());
    let log = cluster.saved().path(Folder::LIFELINE_LOG);
    assert_no_verdict(&cluster, &said, &format!("see {}: waited 1 s for Lifeline's first snapshot", log.display()));
    assert_eq!(cluster.now().cut_ns, 0);
}

#[test]
fn a_worker_that_cannot_be_cut_ends_the_run() {
    let cluster = Cluster::new(Flaw::PowerIsStuck);
    let said = format!("{:#}", cluster.run().unwrap_err());
    let why = "`power off worker-0` failed with code 1: worker-0 still runs after being killed";
    assert_no_verdict(&cluster, &said, why);
}

/// Quorum itself can be killed, and then nobody cleans up. `quorum clean` does it later, from the names alone.
#[test]
fn what_a_killed_run_left_is_removed_later() {
    let cluster = Cluster::new(Flaw::None);
    let now = cluster.now.clone();
    let recovered = async move {
        while !now.lock().unwrap().things.iter().any(|thing| thing.json["id"] == "mch_new") {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let tokio = Runtime::new().unwrap();
    let plan = Cluster::plan();
    tokio.block_on(async {
        // Dropping the whole run is as if Quorum was gone.
        tokio::select! {
            _ = cluster.quorum.run(&plan, std::future::pending()) => panic!("the run ended first"),
            () = recovered => {}
        }
    });
    assert!(cluster.now().things.len() > 6 && !cluster.now().is_on("worker-0"));
    let quorum = &cluster.quorum;
    tokio.block_on(clean::up(&quorum.lab, &plan, &quorum.notes, &quorum.limits)).unwrap();
    cluster.assert_clean();
}
