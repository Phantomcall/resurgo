//! The probe and the load clients, on the real demo service.

use std::fs::{self, File};
use std::io::BufReader;
use std::net::TcpListener;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use resurgo_quorum::evidence::Probe;
use resurgo_quorum::history;
use resurgo_quorum::run::plan::{Fault, Load, Plan};
use resurgo_quorum::watch;
use tokio::runtime::Runtime;

use crate::copy::Copy;

fn read(file: &Path) -> Vec<Probe> {
    fs::read_to_string(file).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn the_probe_sees_the_service_go_and_come_back() {
    let (tokio, folder) = (Runtime::new().unwrap(), tempfile::tempdir().unwrap());
    let _inside = tokio.enter();
    let (files, out) = (folder.path().join("service"), folder.path().join("probe.jsonl"));
    let service = Copy::start(&files, "127.0.0.1:0");
    let address = service.address.clone();
    let probe = watch::probe(&address, File::create(&out).unwrap()).unwrap();
    sleep(Duration::from_millis(700));
    service.kill();
    sleep(Duration::from_millis(700));
    let service = Copy::start(&files, &address);
    sleep(Duration::from_millis(700));
    assert!(!probe.broke_off());
    let counted = tokio.block_on(probe.stop()).unwrap();
    service.kill();

    let seen = read(&out);
    assert_eq!(seen.len() as u64, counted);
    let mut started: Vec<_> = seen.iter().map(|probe| probe.started_at.as_deref()).collect();
    started.dedup();
    // It started again without its memory, so it says another time.
    let [Some(before), None, Some(after)] = started[..] else { panic!("{started:?}") };
    assert_ne!(before, after);
}

/// A service that takes the connection and then says nothing, as a frozen machine does.
#[test]
fn an_answer_that_never_comes_does_not_hold_up_the_next_request() {
    let (tokio, folder) = (Runtime::new().unwrap(), tempfile::tempdir().unwrap());
    let _inside = tokio.enter();
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let out = folder.path().join("probe.jsonl");
    let address = silent.local_addr().unwrap().to_string();
    let probe = watch::probe(&address, File::create(&out).unwrap()).unwrap();
    sleep(Duration::from_millis(1_500));
    let counted = tokio.block_on(probe.stop()).unwrap();
    let seen = read(&out);
    assert_eq!(seen.len() as u64, counted, "the last ones were not waited for");
    assert!((4..=9).contains(&counted), "{counted} requests in 1.5 s");
    for probe in seen {
        let took = Duration::from_nanos(probe.end_ns - probe.start_ns);
        assert_eq!(probe.started_at, None);
        assert!(took >= Duration::from_millis(990) && took < Duration::from_secs(2), "it waited {took:?}");
    }
}

#[test]
fn the_load_clients_history_is_whole() {
    let (tokio, folder) = (Runtime::new().unwrap(), tempfile::tempdir().unwrap());
    let _inside = tokio.enter();
    let service = Copy::start(&folder.path().join("service"), "127.0.0.1:0");
    let plan = Plan {
        run: "r-1".into(),
        fault: Fault::Power,
        strict: false,
        seed: 1,
        commit: "abc".into(),
        worker: "worker-0".into(),
        fault_after_ms: 10_000,
        load: Load { clients: 3, timeout_ms: 5_000, pause_ms: 5, value_bytes: 64 },
        second: None,
        replay_of: None,
    };
    let out = folder.path().join("history.jsonl");
    let load = watch::load(&plan, &service.address, File::create(&out).unwrap());
    service.wait_for_more_writes();
    let counted = tokio.block_on(load.stop()).unwrap();
    let calls = history::read("history.jsonl", "r-1", counted, BufReader::new(File::open(&out).unwrap())).unwrap();
    assert!(calls.len() >= 40);
    let clients: std::collections::BTreeSet<_> = calls.iter().map(|call| call.client.as_str()).collect();
    assert_eq!(clients.into_iter().collect::<Vec<_>>(), ["r-1-c1", "r-1-c2", "r-1-c3"]);
}

/// Such as a disk that is full. The run has to hear about it, and not end with half a file.
#[test]
fn a_file_that_cannot_be_written_is_told() {
    let tokio = Runtime::new().unwrap();
    let _inside = tokio.enter();
    let full = || File::options().write(true).open("/dev/full").unwrap();
    let probe = watch::probe("127.0.0.1:1", full()).unwrap();
    let host = watch::host(full());
    sleep(Duration::from_millis(1_500));
    assert!(probe.broke_off() && host.broke_off());
    let said = tokio.block_on(probe.stop()).unwrap_err().to_string();
    assert_eq!(said, "cannot save what the probe saw");
    let said = tokio.block_on(host.stop()).unwrap_err().to_string();
    assert_eq!(said, "cannot save how busy the host is");
}
