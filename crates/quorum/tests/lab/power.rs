//! Cutting a worker's power, and being sure of it.

use std::fs;
use std::time::Duration;

use resurgo_quorum::lab::State;
use resurgo_quorum::time::now_ns;
use resurgo_quorum::watch;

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

/// The judge tells the two copies apart by this moment. Taken too early, a write of the old one counts for the new one.
#[tokio::test]
async fn the_moment_when_a_worker_is_off_is_noted() {
    let cluster = StandIn::new();
    let (say, wait) = (|said| cluster.write("worker-0", said), || tokio::time::sleep(Duration::from_millis(150)));
    say("on");
    let begun = now_ns();
    let noted = watch::power_off(&cluster.lab.power, "worker-0");
    wait().await;
    let on_until = now_ns();
    // Neither of these is off. The second is a script that fails.
    say("unknown");
    wait().await;
    fs::remove_file(cluster.path("worker-0")).unwrap();
    wait().await;
    let before = now_ns();
    say("off");
    wait().await;
    let after = now_ns();
    // It is on again before anyone asks when it was off.
    say("on");
    let seen = noted.stop().await.unwrap();
    let (off, on) = (seen.off_ns.unwrap(), seen.on_ns.unwrap());
    assert!((before..after).contains(&off), "{off} is not between {before} and {after}");
    assert!((begun..on_until).contains(&on), "{on} is not between {begun} and {on_until}");
    let never = watch::power_off(&cluster.lab.power, "worker-0");
    wait().await;
    assert_eq!(never.stop().await.unwrap().off_ns, None);
}
