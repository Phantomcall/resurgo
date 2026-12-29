//! Freezing virtax's worker program, and being sure of it.

use resurgo_quorum::lab::State;

use crate::stand_in::StandIn;

#[tokio::test]
async fn a_program_is_frozen_and_goes_on_again() {
    let cluster = StandIn::new();
    let pause = &cluster.lab.pause;
    pause.begin("worker-0").await.unwrap();
    assert_eq!(pause.status("worker-0").await.unwrap(), State::On);
    pause.end("worker-0").await.unwrap();
    assert_eq!(pause.status("worker-0").await.unwrap(), State::Off);
    cluster.write("worker-0.pause", "unknown");
    assert_eq!(pause.status("worker-0").await.unwrap(), State::Unknown);
}

/// A run without its fault would pass, and prove nothing.
#[tokio::test]
async fn a_program_that_runs_on_is_an_error() {
    let cluster = StandIn::new();
    cluster.write("stubborn", "");
    let said = cluster.lab.pause.begin("worker-0").await.unwrap_err().to_string();
    assert_eq!(said, "`pause on worker-0` failed with code 3: the pause of worker-0 is off, and not on");
}
