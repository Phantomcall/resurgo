//! A cluster that isn't fit for a run. Then nothing is made, and every reason is told at once.

use std::fs;
use std::time::{Duration, Instant};

use resurgo_quorum::run::harder::{Event, Second};
use resurgo_quorum::run::plan::Fault;
use serde_json::json;

use crate::cluster::{Cluster, Flaw, Now};
use crate::virtax;

fn refused(cluster: &Cluster) -> Vec<String> {
    let said = format!("{:#}", cluster.run().unwrap_err());
    assert!(!cluster.quorum.root.exists(), "a folder was made for a run that never began");
    let mut lines = said.lines().map(str::to_owned);
    assert_eq!(lines.next().unwrap(), "the cluster isn't ready for a run:");
    let lines: Vec<_> = lines.collect();
    // One line for what is wrong, and one for what to do about it.
    lines.chunks(2).map(|two| two.join("\n")).collect()
}

#[test]
fn a_server_that_is_off_is_named() {
    let cluster = Cluster::new(Flaw::None);
    cluster.now().on.insert("ctl-0".into(), None);
    cluster.now().on.insert("worker-1".into(), None);
    let said = refused(&cluster);
    assert_eq!(
        said,
        ["ctl-0", "worker-1"].map(|server| format!("- {server} is off\n  Next: scripts/power on {server}"))
    );
}

/// It stays so after a network cut whose Quorum was killed. Virtax then calls it dead, which doesn't say what to do.
#[test]
fn a_worker_that_is_cut_off_is_named() {
    let cluster = Cluster::new(Flaw::None);
    cluster.now().cut_off = true;
    assert_eq!(refused(&cluster), ["- worker-0 is not connected to the network\n  Next: scripts/link up worker-0"]);
}

/// It stays so after a pause whose Quorum was killed.
#[test]
fn a_program_that_is_frozen_is_named() {
    let cluster = Cluster::new(Flaw::None);
    cluster.now().frozen = true;
    assert_eq!(
        refused(&cluster),
        ["- virtax's worker program is frozen on worker-0\n  Next: scripts/pause off worker-0"]
    );
}

/// On 29 December, virtax still called both workers alive while they were starting.
#[test]
fn a_program_that_has_not_started_is_named() {
    let cluster = Cluster::new(Flaw::None);
    // It never gets there during this test.
    let later = Instant::now() + Duration::from_secs(600);
    cluster.now().on.insert("worker-1".into(), Some(later));
    let what = "- nobody can tell whether virtax's worker program runs on worker-1";
    assert_eq!(refused(&cluster), [format!("{what}\n  Next: try again in a minute. It takes that long after a start")]);
}

#[test]
fn everything_that_is_wrong_is_told_at_once() {
    let cluster = Cluster::new(Flaw::WorkerSeemsDead);
    let mut quorum = cluster.now();
    virtax::add(&mut quorum, "machine", json!({ "id": "mch_2", "name": "other", "on": "worker-0" }));
    quorum.used = 80 << 30;
    drop(quorum);
    let said = refused(&cluster);
    assert_eq!(
        said,
        [
            "- virtax says that worker-1 is dead\n  Next: try again in a minute. It takes that long after a start",
            "- worker-0 already runs 1 of somebody's machines, and the fault would hit them\n  \
             Next: ask whose they are. This shows them: vx machine list",
            "- the shared storage has only 15 GiB left, and a run needs 20\n  \
             Next: remove machines, disks and points that nobody needs. This shows how full it is: vx cluster pool",
        ]
    );
}

/// `--then new-worker-dies` cuts the power of the other worker too. Everything else leaves the machines there alone.
#[test]
fn a_run_that_cuts_both_workers_needs_both_for_itself() {
    let mut cluster = Cluster::new(Flaw::None);
    cluster.plan.second = Some(Second::new(Event::NewWorkerDies, Fault::Power, 7).unwrap());
    let what = "- worker-1 already runs 1 of somebody's machines, and the fault would hit them";
    assert_eq!(refused(&cluster), [format!("{what}\n  Next: ask whose they are. This shows them: vx machine list")]);
}

/// A second Lifeline would work on the same machine, and a second Quorum would cut the same worker. A strict proxy is
/// there only for a run.
#[test]
fn whoever_works_on_the_cluster_has_to_end_first() {
    let cluster = Cluster::new(Flaw::None);
    let process = |number: &str, line: &str| {
        let folder = cluster.path("processes").join(number);
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("cmdline"), line).unwrap();
    };
    process("101", "target/release/resurgo\0--config\0/tmp/x.toml\0run\0");
    // A killed run left this one, and `quorum clean` stops it.
    process("110", "target/release/resurgo\0--config\0/x/results/r-20261228-175805/lifeline.toml\0run\0");
    process("102", "/home/boxd/resurgo/target/release/quorum\0run\0--fault\0power\0");
    process("106", "quorum\0replay\0r-20261228-175805\0");
    process("107", "target/release/quorum\0demo\0");
    process("111", "target/release/quorum\0cost\0");
    process("109", "target/release/resurgo-proxy\0--target\x0010.77.0.100:30001\0");
    // None of these does anything to the cluster.
    process("108", "quorum\0clean\0r-20261228-175805\0");
    process("103", "target/release/resurgo\0status\0");
    process("104", "nano\0resurgo\0run\0");
    process("105", "");
    process(&std::process::id().to_string(), "quorum\0run\0");
    // Linux lists the one that asks twice more, under these names.
    process("self", "quorum\0run\0");
    process("thread-self", "quorum\0run\0");
    fs::create_dir(cluster.path("processes/sys")).unwrap();
    let mut said = refused(&cluster);
    said.sort();
    let told = |who: &str, next: &str| format!("- this is still running, and has to end first: {who}\n  Next: {next}");
    let stop = |number: &str| format!("wait until it is done, or stop it with: kill {number}");
    assert_eq!(
        said,
        [
            told("/home/boxd/resurgo/target/release/quorum run --fault power", &stop("102")),
            told("quorum replay r-20261228-175805", &stop("106")),
            told("target/release/quorum cost", &stop("111")),
            told("target/release/quorum demo", &stop("107")),
            told("target/release/resurgo --config /tmp/x.toml run", &stop("101")),
            told(
                "target/release/resurgo --config /x/results/r-20261228-175805/lifeline.toml run",
                "target/release/quorum clean r-20261228-175805"
            ),
            told("target/release/resurgo-proxy --target 10.77.0.100:30001", &stop("109")),
        ]
    );
}

#[test]
fn a_full_host_is_named() {
    let mut cluster = Cluster::new(Flaw::None);
    cluster.quorum.limits.host_bytes = u64::MAX;
    let said = refused(&cluster);
    assert!(said[0].starts_with("- the host's disk has only ") && said.len() == 1, "{said:?}");
}

/// It takes a snapshot every half second. When the storage is full, the machine freezes.
#[test]
fn strict_mode_needs_more_storage() {
    let mut cluster = Cluster::new(Flaw::None);
    cluster.now().used = 30 << 30;
    // So that a normal run is refused too, but only for this.
    cluster.quorum.limits.host_bytes = u64::MAX;
    let storage =
        |cluster: &Cluster| refused(cluster).iter().any(|wrong| wrong.contains("65 GiB left, and a run needs 80"));
    assert!(!storage(&cluster));
    cluster.plan = Cluster::strict_plan();
    assert!(storage(&cluster));
}

/// Each of these alone, because cleaning up can fail at any of them. What others have is not our business.
#[test]
fn what_an_earlier_run_left_is_named() {
    const OLD: &str = "r-20261227-090000";
    type Leave = fn(&mut Now, &str);
    let ways: [(&str, Leave); 5] = [
        ("port", |now, name| drop(virtax::add(now, "port", json!({ "id": "prt_9", "name": name })))),
        ("machine", |now, name| {
            drop(virtax::add(now, "machine", json!({ "id": "mch_9", "name": name, "on": "worker-1" })));
        }),
        ("snapshot", |now, name| {
            let labels = json!({ "resurgo/machine": name });
            virtax::add(now, "point", json!({ "id": "pnt_9", "name": "resurgo", "labels": labels }));
        }),
        ("disk", |now, name| drop(virtax::add(now, "disk", json!({ "id": "dsk_9", "name": name })))),
        ("network", |now, name| drop(virtax::add(now, "network", json!({ "id": "net_9", "name": name })))),
    ];
    let expected = [format!("- run {OLD} left something in the cluster\n  Next: target/release/quorum clean {OLD}")];
    for (what, leave) in ways {
        let cluster = Cluster::new(Flaw::None);
        for name in [OLD, "r-shop", "r-20261227"] {
            leave(&mut cluster.now(), name);
        }
        assert_eq!(refused(&cluster), expected, "{what}");
    }
    // A disk that Lifeline copied has only the recovery's id, but then the run's notes are still there.
    let cluster = Cluster::new(Flaw::None);
    fs::create_dir_all(cluster.path("notes").join(OLD)).unwrap();
    assert_eq!(refused(&cluster), expected);
}
