//! What Quorum asks virtax.

use resurgo_quorum::lab::{Point, Worker};

use crate::stand_in::{KEY, StandIn};

#[tokio::test]
async fn the_workers_are_read() {
    let cluster = StandIn::new();
    let worker = |name: &str| Worker { name: name.into(), health: "alive".into() };
    assert_eq!(cluster.lab.vx.workers().await.unwrap(), [worker("worker-0"), worker("worker-1")]);
    assert_eq!(cluster.read("calls"), format!("node list --json | api 10.77.0.10, key {KEY}\n"));
}

#[tokio::test]
async fn the_snapshots_of_a_machine_are_read() {
    let cluster = StandIn::new();
    let points = cluster.lab.vx.points("resurgo/machine=m5-ask").await.unwrap();
    let made = "2026-12-28T12:55:26.974601657Z".parse().unwrap();
    assert_eq!(points, [Point { id: "pnt_6f833470ec3db7de81f2".into(), made, ready: true }]);
    assert!(cluster.read("calls").starts_with("point list --label resurgo/machine=m5-ask --json |"));
}

/// Messages and saved files are public. The key must never be in them.
#[tokio::test]
async fn the_key_is_never_shown() {
    let cluster = StandIn::new();
    let failed = cluster.lab.vx.ask::<serde_json::Value>(&["machine", "get", "mch_1"]).await.unwrap_err();
    assert_eq!(format!("{failed:#}"), "`vx machine get mch_1` failed with code 1: error: there is no such machine");
    let all = format!("{failed:?} {:?}", cluster.lab.vx);
    assert!(!all.contains(KEY), "{all}");
}

#[tokio::test]
async fn an_answer_in_another_format_is_refused() {
    let cluster = StandIn::new();
    let read = cluster.lab.vx.ask::<Vec<u64>>(&["node", "list"]).await;
    let said = read.unwrap_err().to_string();
    assert_eq!(said, "`vx node list` gave an answer that can't be read");
}
