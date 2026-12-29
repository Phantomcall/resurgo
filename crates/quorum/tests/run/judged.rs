//! Runs that end with a verdict.

use std::collections::BTreeSet;
use std::fs;
use std::time::{Duration, Instant};

use resurgo_quorum::judge::{Judgement, Outcome};
use resurgo_quorum::keep::{Folder, load};

use crate::cluster::{Cluster, Flaw, KEY, RUN};

pub fn outcomes(judged: &Judgement) -> [Outcome; 5] {
    judged.promises.each_ref().map(|promise| promise.outcome)
}

use Outcome::{Fail, NotRun, Pass};

#[test]
fn a_good_recovery_passes() {
    let cluster = Cluster::new(Flaw::None);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(judged.passed, "{judged:#?}");
    // Otherwise the run proved little: a snapshot is a little old, so something has to be lost.
    assert!(judged.numbers.data_lost_ms > Some(0) && judged.numbers.writes_confirmed > 50, "{judged:#?}");
    cluster.assert_clean();

    let freeze = resurgo_report::CODE_FREEZE.parse().unwrap();
    let shown = resurgo_report::one(&cluster.quorum.root, RUN, freeze).unwrap();
    assert!(shown.passed());
    let screen = shown.screen(false);
    assert!(screen.contains("the power of worker-0 is cut"), "{screen}");
}

/// Then the restored snapshot isn't noted before the fault, and Quorum has to ask for it later.
#[test]
fn a_snapshot_that_nobody_noted_is_asked_for() {
    let cluster = Cluster::new(Flaw::VirtaxIsSilentEarly);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, NotRun], "{judged:#?}");
    cluster.assert_clean();
}

/// The other promises can still be judged. And nobody waits for something that can't come back.
#[test]
fn without_the_snapshots_time_there_is_no_first_verdict() {
    let cluster = Cluster::new(Flaw::NobodyKnowsTheSnapshot);
    let began = Instant::now();
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [NotRun, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(!judged.passed);
    // It would wait for 20 s, and a run takes at least 8 s more.
    assert!(began.elapsed() < Duration::from_secs(25), "it waited for the snapshot");
    cluster.assert_clean();
}

/// So that anyone can judge the run again, and see what happened.
#[test]
fn everything_is_saved_except_the_key() {
    let cluster = Cluster::new(Flaw::None);
    cluster.run().unwrap();
    let folder = cluster.saved();
    let files: BTreeSet<_> = fs::read_dir(folder.path("")).unwrap().map(|file| file.unwrap().file_name()).collect();
    let files: Vec<_> = files.iter().map(|file| file.to_str().unwrap()).collect();
    let expected = [
        "direct.jsonl",
        "history.jsonl",
        "host.jsonl",
        "lifeline.log",
        "lifeline.toml",
        "moments.json",
        "plan.json",
        "probe.jsonl",
        "recovery.json",
        "stored.json",
        "summary.json",
    ];
    assert_eq!(files, expected);
    for file in files {
        let text = folder.read(file).unwrap().unwrap();
        assert!(!text.contains(KEY), "the key is in {file}");
        assert!(!text.is_empty(), "{file} is empty");
    }
    let log = folder.read(Folder::LIFELINE_LOG).unwrap().unwrap();
    assert_eq!(log.lines().next(), Some("a careless line with the key (the cluster's key) in it"));
    let saved = load(&folder).unwrap();
    assert_eq!(saved.plan, Cluster::plan());
    // The times are the true ones, as far as the pretend cluster knows them.
    let (evidence, now) = (&saved.evidence, cluster.now());
    assert!(evidence.fault_ns < now.cut_ns && now.cut_ns < evidence.power_off_ns.unwrap());
    let first_call = evidence.calls.iter().map(|call| call.start_ns).min().unwrap();
    let after = (evidence.fault_ns - first_call) / 1_000_000;
    assert!((1_450..3_000).contains(&after), "the fault came {after} ms after the first write, not 1500");
    assert!(evidence.returned.unwrap().back_ns > now.healthy_ns);
    assert_eq!(saved.recovery.as_deref(), Some("rec_1798470000000"), "the first one failed, and this one did it");
    // The snapshot is the one that brought the machine back, and not the one of the first try.
    let read = |file| serde_json::from_str::<serde_json::Value>(&folder.read(file).unwrap().unwrap()).unwrap();
    assert_eq!(read(Folder::MOMENTS)["snapshot"]["point"], read(Folder::RECOVERY)["point"]);
    // One direct write before the fault, and one after the old worker was back.
    let (fault, back) = (saved.evidence.fault_ns, saved.evidence.returned.unwrap().back_ns);
    let [first, second] = &saved.evidence.direct[..] else { panic!("{:?}", saved.evidence.direct) };
    assert!(first.end_ns < fault && second.start_ns > back);
}

#[test]
fn a_lost_memory_is_no_good_recovery() {
    let cluster = Cluster::new(Flaw::MemoryIsLost);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Fail, Pass, Pass, Pass, NotRun], "{judged:#?}");
    assert!(!judged.passed);
    cluster.assert_clean();
}

#[test]
fn an_old_copy_that_comes_back_is_found() {
    let cluster = Cluster::new(Flaw::OldCopyReturns);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged)[2], Fail, "{judged:#?}");
    assert!(judged.promises[2].reason.starts_with("The old worker came back running 1 machine"));
    cluster.assert_clean();
}

/// That is Resurgo's failure, so it is a verdict, and the run is shown.
#[test]
fn a_recovery_that_never_comes_is_a_failed_run() {
    fails_without_a_recovery(Flaw::LifelineSleeps);
}

#[test]
fn a_lifeline_that_crashes_is_a_failed_run() {
    fails_without_a_recovery(Flaw::LifelineCrashes);
}

fn fails_without_a_recovery(flaw: Flaw) {
    let cluster = Cluster::new(flaw);
    let judged = cluster.run().unwrap();
    assert!(!judged.passed);
    assert!(judged.promises.iter().all(|promise| promise.outcome != Pass), "{judged:#?}");
    assert_eq!(cluster.saved().read(Folder::RECOVERY).unwrap(), None);
    assert_eq!(cluster.saved().read(Folder::BROKE_OFF).unwrap(), None);
    let freeze = resurgo_report::CODE_FREEZE.parse().unwrap();
    assert!(!resurgo_report::one(&cluster.quorum.root, RUN, freeze).unwrap().passed());
    cluster.assert_clean();
}
