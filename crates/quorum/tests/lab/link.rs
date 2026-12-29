//! Cutting a worker off from the network, and being sure of it.

use crate::stand_in::StandIn;

#[tokio::test]
async fn a_worker_is_cut_off_and_connected_again() {
    let cluster = StandIn::new();
    let link = &cluster.lab.link;
    link.cut("worker-0").await.unwrap();
    assert!(!link.is_connected("worker-0").await.unwrap());
    link.connect("worker-0").await.unwrap();
    assert!(link.is_connected("worker-0").await.unwrap());
    cluster.write("worker-0.link", "unknown");
    assert!(!link.is_connected("worker-0").await.unwrap(), "that isn't certain");
}

/// A run without its fault would pass, and prove nothing.
#[tokio::test]
async fn a_link_that_stays_up_is_an_error() {
    let cluster = StandIn::new();
    cluster.write("stubborn", "");
    let said = cluster.lab.link.cut("worker-0").await.unwrap_err().to_string();
    assert_eq!(said, "`link down worker-0` failed with code 3: the link of worker-0 is up, and not down");
}

#[tokio::test]
async fn the_control_server_is_never_cut_off() {
    let cluster = StandIn::new();
    let said = cluster.lab.link.cut("ctl-0").await.unwrap_err().to_string();
    assert_eq!(said, "Quorum only cuts workers off from the network, not ctl-0");
    assert!(!cluster.path("ctl-0.link").exists(), "the script was asked to");
}
