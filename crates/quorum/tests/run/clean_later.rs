//! `quorum clean`, after a run whose Quorum was killed. Then nobody cleaned up, and Lifeline and the strict proxy may
//! still work.

use std::fs;
use std::time::Duration;

use resurgo_quorum::keep::Folder;
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, KEY, RUN};
use crate::leftover::Leftover;

const TERM: i32 = 15;
const KILL: i32 = 9;

/// A run whose Quorum is gone just after the new copy was made.
fn killed() -> Cluster {
    let (cluster, plan) = (Cluster::new(Flaw::None), Cluster::plan());
    let now = cluster.now.clone();
    let recovered = async move {
        while !now.lock().unwrap().things.iter().any(|thing| thing.json["id"] == "mch_new") {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    Runtime::new().unwrap().block_on(async {
        // Dropping the whole run is as if Quorum was gone.
        tokio::select! {
            _ = cluster.quorum.run(&plan, std::future::pending()) => panic!("the run ended first"),
            () = recovered => {}
        }
    });
    assert!(cluster.now().things.len() > 6 && !cluster.now().is_on("worker-0"));
    cluster
}

fn clean(cluster: &Cluster) -> anyhow::Result<()> {
    Runtime::new().unwrap().block_on(cluster.quorum.clean(RUN))
}

/// The names of the saved files that have the cluster's key in them.
fn with_the_key(cluster: &Cluster) -> Vec<String> {
    let files = fs::read_dir(cluster.saved().path("")).unwrap().map(|file| file.unwrap().path());
    let files = files.filter(|file| fs::read_to_string(file).unwrap().contains(KEY));
    files.map(|file| file.file_name().unwrap().to_str().unwrap().to_owned()).collect()
}

#[test]
fn everything_goes_and_so_do_its_programs() {
    let cluster = killed();
    let mut lifeline = Leftover::lifeline(&cluster, &cluster.saved().path(Folder::LIFELINE), ":");
    let mut proxy = Leftover::proxy(&cluster, &cluster.saved().path(""));
    // Lifeline's log is published too, and nobody has looked through it yet.
    assert_eq!(with_the_key(&cluster), [Folder::LIFELINE_LOG]);
    clean(&cluster).unwrap();
    assert_eq!((lifeline.ended_by(), proxy.ended_by()), (Some(TERM), Some(TERM)));
    assert_eq!(with_the_key(&cluster), [""; 0]);
    cluster.assert_clean();
    let why = || cluster.saved().read(Folder::BROKE_OFF).unwrap();
    assert_eq!(why().as_deref(), Some("Quorum ended before the run did\n"));
    // Whoever isn't sure can do it again. What is known about the run stays.
    cluster.saved().write(Folder::BROKE_OFF, "it was stopped by hand\n").unwrap();
    clean(&cluster).unwrap();
    assert_eq!(why().as_deref(), Some("it was stopped by hand\n"));
    cluster.assert_clean();
}

/// It has a verdict, so nothing broke off.
#[test]
fn a_finished_run_stays_finished() {
    let cluster = Cluster::new(Flaw::None);
    cluster.run().unwrap();
    clean(&cluster).unwrap();
    assert_eq!(cluster.saved().read(Folder::BROKE_OFF).unwrap(), None);
    cluster.assert_clean();
}

#[test]
fn a_lifeline_that_does_not_listen_is_killed() {
    let mut cluster = killed();
    cluster.quorum.limits.stopping = Duration::from_millis(300);
    let mut lifeline = Leftover::lifeline(&cluster, &cluster.saved().path(Folder::LIFELINE), "trap '' TERM");
    clean(&cluster).unwrap();
    assert_eq!(lifeline.ended_by(), Some(KILL));
    cluster.assert_clean();
}

/// Then the run may still be going on, and this is its own Lifeline at work. So nothing at all is touched.
#[test]
fn nothing_is_touched_while_somebody_else_works() {
    let cluster = killed();
    let things = cluster.now().things.len();
    let mut lifeline = Leftover::lifeline(&cluster, &cluster.saved().path(Folder::LIFELINE), ":");
    let mut proxy = Leftover::proxy(&cluster, &cluster.saved().path(""));
    let other_run = cluster.path("repository/results/r-another");
    fs::create_dir(&other_run).unwrap();
    // A Quorum is never this run's own, wherever somebody started it.
    let clean_that = "target/release/quorum clean r-another";
    let others: [(&dyn Fn() -> Leftover, &str); 3] = [
        (&|| Leftover::quorum(&cluster, &cluster.saved().path("")), "wait until it is done, or stop it with: kill "),
        (&|| Leftover::lifeline(&cluster, &other_run.join(Folder::LIFELINE), ":"), clean_that),
        (&|| Leftover::proxy(&cluster, &other_run), clean_that),
    ];
    for (start, next) in others {
        let mut other = start();
        let said = format!("{:#}", clean(&cluster).unwrap_err());
        assert!(said.starts_with("this is still running, and has to end first:\n- target/release/"), "{said}");
        assert_eq!(said.lines().count(), 3, "only the other one is named: {said}");
        assert!(said.lines().last().unwrap().starts_with(&format!("  Next: {next}")), "{said}");
        assert_eq!([&mut other, &mut lifeline, &mut proxy].map(Leftover::ended_by), [None; 3]);
        assert!(cluster.now().things.len() >= things && !cluster.now().is_on("worker-0"));
    }
}
