//! A cluster that isn't fit for a run. Then nothing is made, and every reason is told at once.

use std::fs;

use serde_json::json;

use crate::cluster::{Cluster, Flaw, Now};
use crate::virtax;

fn refused(cluster: &Cluster) -> Vec<String> {
    let said = format!("{:#}", cluster.run().unwrap_err());
    assert!(!cluster.quorum.root.exists(), "a folder was made for a run that never began");
    let mut lines = said.lines().map(str::to_owned);
    assert_eq!(lines.next().unwrap(), "the cluster isn't ready for a run:");
    lines.collect()
}

#[test]
fn a_server_that_is_off_is_named() {
    let cluster = Cluster::new(Flaw::None);
    cluster.now().on.insert("ctl-0".into(), None);
    cluster.now().on.insert("worker-1".into(), None);
    let said = refused(&cluster);
    assert_eq!(
        said,
        ["ctl-0", "worker-1"]
            .map(|server| { format!("- {server} is off. Turn it on with: scripts/power on {server}") })
    );
}

#[test]
fn everything_that_is_wrong_is_told_at_once() {
    let cluster = Cluster::new(Flaw::None);
    let mut quorum = cluster.now();
    // It was turned on just now, so virtax still calls it dead.
    quorum.on.insert("worker-1".into(), Some(std::time::Instant::now() + std::time::Duration::from_secs(60)));
    virtax::add(&mut quorum, "machine", json!({ "id": "mch_2", "name": "other", "on": "worker-0" }));
    quorum.used = 80 << 30;
    drop(quorum);
    let said = refused(&cluster);
    assert_eq!(
        said,
        [
            "- virtax says that worker-1 is dead. After a start, that takes up to a minute",
            "- worker-0 already runs 1 of somebody's machines, and the fault would hit them. See: vx machine list",
            "- the shared storage has only 15 GiB left. See: vx cluster pool",
        ]
    );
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
    process("102", "/home/boxd/resurgo/target/release/quorum\0run\0--fault\0power\0");
    process("106", "quorum\0replay\0r-20261228-175805\0");
    process("107", "target/release/quorum\0demo\0");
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
    assert_eq!(
        said,
        [
            "- this is still running, and has to end first: /home/boxd/resurgo/target/release/quorum run --fault power",
            "- this is still running, and has to end first: quorum replay r-20261228-175805",
            "- this is still running, and has to end first: target/release/quorum demo",
            "- this is still running, and has to end first: target/release/resurgo --config /tmp/x.toml run",
            "- this is still running, and has to end first: target/release/resurgo-proxy --target 10.77.0.100:30001",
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
    let expected = [format!("- run {OLD} left something in the cluster. Remove it with: quorum clean {OLD}")];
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
