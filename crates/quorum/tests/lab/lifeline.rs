//! Starting and stopping Lifeline, and reading its record. A script stands in for it, but its settings are read by the
//! real Lifeline's own code.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use resurgo_lifeline::config::Config;
use resurgo_lifeline::power::{Commands, Power, PowerState};
use resurgo_quorum::keep::Folder;
use resurgo_quorum::watch::Lifeline;
use tokio::time::sleep;

use crate::stand_in::{KEY, StandIn, runs};

const LIMIT: Duration = Duration::from_secs(10);

/// What Lifeline saved about a real recovery on 28 December.
const REAL: &str =
    include_str!("../../../../results/manual-2026-12-28-storage/power-cuts-005257/recoveries/rec_1798419222093.json");

fn start(cluster: &StandIn) -> (Lifeline, Folder) {
    let folder = Folder::create(&cluster.path("repository"), "r-1").unwrap();
    let started = Lifeline::start(&cluster.lab, &cluster.path("resurgo"), &cluster.path("state"), None, &folder);
    (started.unwrap(), folder)
}

async fn wait_for(folder: &Folder, text: &str) -> String {
    let begun = Instant::now();
    loop {
        let log = folder.read(Folder::LIFELINE_LOG).unwrap().unwrap();
        if log.contains(text) {
            return log;
        }
        assert!(begun.elapsed() < LIMIT, "{text:?} is not in its log: {log:?}");
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn lifeline_is_started_and_stopped() {
    let cluster = StandIn::new();
    let (lifeline, folder) = start(&cluster);
    let settings = folder.path(Folder::LIFELINE);
    let log = wait_for(&folder, "started").await;
    let expected =
        format!("started with --config {} run, api 10.77.0.10, and a key of {} letters", settings.display(), KEY.len());
    assert_eq!(log.trim(), expected);
    lifeline.stop(LIMIT).await.unwrap();
    assert!(wait_for(&folder, "stopped").await.ends_with("stopped\n"));
}

/// The real Lifeline has to accept our settings, and its power commands have to work.
#[tokio::test]
async fn the_real_lifeline_understands_its_settings() {
    let cluster = StandIn::new();
    let (lifeline, folder) = start(&cluster);
    let config = Config::read(&folder.path(Folder::LIFELINE)).unwrap();
    assert_eq!(config.state_dir, cluster.path("state"));
    assert_eq!((config.dead_after, config.strict), (Duration::from_secs(15), false));
    let power = Commands(config.power);
    cluster.write("worker-0", "on");
    assert_eq!(power.status("worker-0").await, PowerState::On);
    power.off("worker-0").await.unwrap();
    assert_eq!(power.status("worker-0").await, PowerState::Off);
    assert!(!fs::read_to_string(folder.path(Folder::LIFELINE)).unwrap().contains(KEY));
    lifeline.stop(LIMIT).await.unwrap();
}

/// Strict mode comes with the proxy's address, so that Lifeline can't talk to another one, or to none.
#[tokio::test]
async fn the_strict_proxys_address_turns_strict_mode_on() {
    let cluster = StandIn::new();
    let folder = Folder::create(&cluster.path("repository"), "r-1").unwrap();
    let (program, state, proxy) = (cluster.path("resurgo"), cluster.path("state"), "127.0.0.7:7000".parse().unwrap());
    let lifeline = Lifeline::start(&cluster.lab, &program, &state, Some(proxy), &folder).unwrap();
    let config = Config::read(&folder.path(Folder::LIFELINE)).unwrap();
    assert_eq!((config.strict, config.proxy.as_str()), (true, "http://127.0.0.7:7000"));
    assert_eq!(config.power.len(), 2);
    lifeline.stop(LIMIT).await.unwrap();
}

#[tokio::test]
async fn a_lifeline_that_ends_or_hangs_is_noticed() {
    let cluster = StandIn::new();
    cluster.write("broken", "");
    let (lifeline, folder) = start(&cluster);
    wait_for(&folder, "cannot connect to virtax").await;
    let begun = Instant::now();
    while runs(&cluster.read("process")) {
        assert!(begun.elapsed() < LIMIT);
        sleep(Duration::from_millis(10)).await;
    }
    let said = lifeline.stop(LIMIT).await.unwrap_err().to_string();
    assert_eq!(said, "Lifeline ended by itself (exit status: 1)");

    let cluster = StandIn::new();
    cluster.write("stubborn", "");
    let (lifeline, folder) = start(&cluster);
    wait_for(&folder, "started").await;
    sleep(Duration::from_millis(200)).await;
    let said = lifeline.stop(Duration::from_millis(300)).await.unwrap_err().to_string();
    assert_eq!(said, "Lifeline didn't stop in 0.3 s, so it was killed");
}

/// When a run breaks off, Lifeline must not go on alone and work on the next run's machine.
#[tokio::test]
async fn lifeline_does_not_outlive_the_run() {
    let cluster = StandIn::new();
    let (lifeline, folder) = start(&cluster);
    wait_for(&folder, "started").await;
    let process = cluster.read("process");
    assert!(runs(&process));
    drop(lifeline);
    let begun = Instant::now();
    while runs(&process) {
        assert!(begun.elapsed() < LIMIT, "it still runs");
        sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn the_newest_recovery_of_the_machine_is_read() {
    let cluster = StandIn::new();
    let (lifeline, _folder) = start(&cluster);
    assert_eq!(lifeline.recovery("shop").unwrap(), None, "Lifeline has no folder for them yet");
    let state = cluster.path("state/recoveries");
    fs::create_dir_all(&state).unwrap();
    assert_eq!(lifeline.recovery("shop").unwrap(), None);
    let save = |state: &Path, id: &str, from: &str, to: &str| {
        let text = REAL.replace("rec_1798419222093", id).replace(from, to);
        fs::write(state.join(format!("{id}.json")), &text).unwrap();
        text
    };
    // An earlier one has fewer digits here, so its name comes later in the alphabet.
    save(&state, "rec_999", "\"done\"", "\"failed\"");
    let text = save(&state, "rec_1798419222093", "", "");
    save(&state, "rec_1798419222099", "\"machine\": \"shop\"", "\"machine\": \"other\"");
    fs::write(state.join("rec_1798419222100.part"), "{").unwrap();
    let read = lifeline.recovery("shop").unwrap().unwrap();
    assert_eq!((read.id.as_str(), read.result.as_str()), ("rec_1798419222093", "done"));
    assert_eq!(read.point.as_deref(), Some("pnt_49735592e7c9439a7f76"));
    assert_eq!(read.text, text, "the report needs all of it");
    fs::write(state.join("rec_1798419222101.json"), "{").unwrap();
    assert!(lifeline.recovery("shop").is_err());
    lifeline.stop(LIMIT).await.unwrap();
}
