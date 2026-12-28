//! Cutting a worker's power, and being sure of it.

use resurgo_quorum::lab::State;

use crate::stand_in::StandIn;

#[tokio::test]
async fn a_worker_is_turned_off_and_on() {
    let cluster = StandIn::new();
    let power = &cluster.lab.power;
    power.off("worker-0").await.unwrap();
    assert_eq!(power.status("worker-0").await.unwrap(), State::Off);
    power.on("worker-0").await.unwrap();
    assert_eq!(power.status("worker-0").await.unwrap(), State::On);
}

/// What isn't certain is never taken for off: then two copies could run.
#[tokio::test]
async fn only_off_is_off() {
    let cluster = StandIn::new();
    let power = &cluster.lab.power;
    for said in ["unknown", "offline", "", "on\noff"] {
        cluster.write("worker-0", said);
        assert_eq!(power.status("worker-0").await.unwrap(), State::Unknown, "{said:?}");
    }
    cluster.write("unsure", "");
    let said = power.off("worker-0").await.unwrap_err().to_string();
    assert_eq!(said, r#"`power off worker-0` said "unknown", not "off""#);
    cluster.write("stubborn", "");
    let said = power.off("worker-0").await.unwrap_err().to_string();
    assert_eq!(said, "`power off worker-0` failed with code 3: worker-0 still runs after being killed");
}

/// It has the storage of the whole cluster.
#[tokio::test]
async fn the_control_server_is_never_cut() {
    let cluster = StandIn::new();
    cluster.write("ctl-0", "on");
    let said = cluster.lab.power.off("ctl-0").await.unwrap_err().to_string();
    assert_eq!(said, "Quorum only cuts the power of workers, not of ctl-0");
    assert_eq!(cluster.read("ctl-0"), "on");
}
