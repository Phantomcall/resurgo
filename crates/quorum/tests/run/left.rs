//! Runs that can't clean up after themselves. Their verdict is as good as any, but somebody has to hear of it.

use std::future::{pending, ready};
use std::time::Duration;

use resurgo_quorum::keep::Folder;
use resurgo_quorum::run::ended::Ended;
use resurgo_quorum::run::plan::Plan;
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, RUN};

/// Its snapshots can't be removed.
fn stuck() -> Cluster {
    let mut cluster = Cluster::new(Flaw::SnapshotsStay);
    cluster.quorum.limits.cleaning = Duration::from_secs(3);
    cluster
}

/// Which of the errors is the last one depends on how busy this computer is.
fn assert_told(ended: &Ended) {
    let left = ended.left.as_deref().unwrap();
    let begin = format!("cleaning up after run {RUN} failed: waited 3 s for everything to be gone: `vx ");
    assert!(left.starts_with(&begin), "{left}");
    // On a line of its own, or it is hard to find behind what virtax said.
    assert_eq!(left.lines().last(), Some(&*format!("Next: target/release/quorum clean {RUN}")), "{left}");
}

#[test]
fn the_verdict_stays_and_the_next_run_waits() {
    let mut cluster = stuck();
    let ended = cluster.end(pending()).unwrap();
    assert_told(&ended);
    let verdict = ended.verdict.unwrap();
    assert!(verdict.passed, "{:#?}", verdict.promises);
    assert!(cluster.saved().read(Folder::SUMMARY).unwrap().is_some());
    // They tell `quorum clean` which copied disks are this run's.
    assert!(cluster.path("notes").join(RUN).exists());

    let runtime = Runtime::new().unwrap();
    let next = Plan { run: "r-20261228-160000".into(), ..Cluster::plan() };
    // It is stopped as soon as it begins, because only whether it begins is of interest.
    let begin = |cluster: &Cluster| runtime.block_on(cluster.quorum.run(&next, ready(())));
    let refused = begin(&cluster).err().expect("the next run began").to_string();
    let why = format!("- run {RUN} left something in the cluster\n  Next: target/release/quorum clean {RUN}");
    assert_eq!(refused, format!("the cluster isn't ready for a run:\n{why}"));

    // The storage answers again, and what the message says is enough.
    cluster.now().flaw = Flaw::None;
    cluster.quorum.limits.cleaning = Duration::from_secs(20);
    runtime.block_on(cluster.quorum.clean(RUN)).unwrap();
    cluster.assert_clean();
    assert_eq!(begin(&cluster).unwrap().left, None);
}

/// Neither may hide the other.
#[test]
fn a_run_without_a_verdict_tells_both() {
    let cluster = stuck();
    let now = cluster.now.clone();
    let protected = async move {
        while now.lock().unwrap().count < 3 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let ended = cluster.end(protected).unwrap();
    assert_told(&ended);
    let said = format!("{:#}", ended.verdict.unwrap_err());
    assert_eq!(said, format!("run {RUN} broke off, so it has no verdict: it was stopped by hand"));
    assert_eq!(cluster.saved().read(Folder::BROKE_OFF).unwrap().as_deref(), Some("it was stopped by hand\n"));
}
