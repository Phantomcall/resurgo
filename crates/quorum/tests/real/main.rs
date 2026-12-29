//! Judges runs of the real demo service and the real load clients, on this computer. So it notices when they and our
//! readers no longer agree on a format.
//!
//! There is no cluster here. A copy of the service's files stands in for the snapshot, and a second service that
//! starts from them is the new copy. It has the old one's address, as after a real recovery. Only its memory is new,
//! because no machine was restored.

mod copy;
mod door;

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use copy::Copy;
use resurgo_load::Plan;
use resurgo_quorum::evidence::{Evidence, Probe, Returned};
use resurgo_quorum::history::{self, Answer, Call, Totals};
use resurgo_quorum::judge::{Outcome, judge};
use resurgo_quorum::stored;
use tokio::runtime::Runtime;
use tokio::sync::watch;

const VALUE_BYTES: usize = 64;

/// How the old copy ends.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// Its power is cut.
    Dead,
    /// It is only believed to be dead. New clients can't reach it, but it goes on serving those that it has.
    Alive,
}

#[test]
fn a_recovery_is_judged() {
    let mut run = record(End::Dead);
    let judged = judge(&run);
    let [bounded_loss, others @ ..] = &judged.promises;
    // The service was started again and not restored, and the judge notices.
    assert!(bounded_loss.to_string().starts_with("fail: The service restarted and lost its memory"), "{judged:#?}");
    assert!(others[..3].iter().all(|promise| promise.outcome == Outcome::Pass), "{judged:#?}");

    // A real restore keeps the memory. With it, everything is as promised.
    let before = run.probes[0].started_at.clone();
    run.probes.iter_mut().for_each(|probe| probe.started_at.clone_from(&before));
    let judged = judge(&run);
    assert!(judged.passed, "{judged:#?}");
    assert!(judged.numbers.data_lost_ms > Some(0), "nothing was lost, so this proved little: {judged:#?}");
}

#[test]
fn an_old_copy_that_lives_on_is_noticed() {
    let judged = judge(&record(End::Alive));
    let one_copy = judged.promises[2].to_string();
    assert!(one_copy.starts_with("fail: Another copy took a write after the power-off"), "{judged:#?}");
}

/// Makes a run: load, a snapshot, the end of the old copy, and a new one from the snapshot.
fn record(end: End) -> Evidence {
    let folder = tempfile::tempdir().unwrap();
    let (first, second, lines) =
        (folder.path().join("1"), folder.path().join("2"), folder.path().join("history.jsonl"));

    let old = Copy::start(&first, "127.0.0.1:0");
    let address = old.address.clone();
    let mut probes = vec![probe(&address)];
    let mut direct = vec![write_direct(&address, 1)];

    let clients = Runtime::new().unwrap();
    let (stop, stopped) = watch::channel(false);
    let plan = Plan {
        target: format!("http://{address}"),
        run: "r-1".into(),
        clients: 4,
        prefix: "c".into(),
        timeout: Duration::from_secs(5),
        value_bytes: VALUE_BYTES,
        pause: Duration::from_millis(5),
    };
    let load = clients.spawn(resurgo_load::run(plan, File::create(&lines).unwrap(), stopped));

    old.wait_for_more_writes();
    let snapshot_ns = now_ns();
    copy_files(&first, &second);
    old.wait_for_more_writes();

    let fault_ns = now_ns();
    let old = match end {
        End::Dead => {
            old.kill();
            None
        }
        End::Alive => Some(old.stop_listening()),
    };
    let power_off_ns = now_ns();
    let new = Copy::start(&second, &address);
    // The clients still write to the old copy when it is alive.
    old.as_ref().unwrap_or(&new).wait_for_more_writes();
    probes.push(probe(&address));
    stop.send(true).unwrap();
    let counted = clients.block_on(load).unwrap().unwrap();

    let back_ns = now_ns();
    direct.push(write_direct(&address, 2));
    let counted = Totals { confirmed: counted.ok, failed: counted.failed, unknown: counted.unknown };
    let calls = history::read("history.jsonl", "r-1", counted, BufReader::new(File::open(&lines).unwrap())).unwrap();
    let log = copy::ask(&address, "GET /log?from=0", "");
    Evidence {
        strict: false,
        fault_ns,
        power_off_ns: Some(power_off_ns),
        still_on_ns: None,
        restoring_ns: None,
        snapshot_ns: Some(snapshot_ns),
        // Nobody looked at a kernel here, so only the writes can show the second copy.
        returned: Some(Returned { back_ns, machines: 0, copies: None }),
        called_off: false,
        helped: false,
        calls,
        direct,
        probes,
        stored: Some(stored::read("stored.json", VALUE_BYTES, &log).unwrap()),
    }
}

fn copy_files(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for file in fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}

fn probe(address: &str) -> Probe {
    let start_ns = now_ns();
    let answer: serde_json::Value = serde_json::from_str(&copy::ask(address, "GET /memory", "")).unwrap();
    Probe { start_ns, end_ns: now_ns(), started_at: Some(answer["started_at"].as_str().unwrap().into()) }
}

fn write_direct(address: &str, seq: u64) -> Call {
    let start_ns = now_ns();
    // As the load clients make it: the name, filled up with `x`.
    let value = format!("{:x<VALUE_BYTES$}", format!("r-1-direct-{seq}-"));
    let body = serde_json::json!({ "client": "r-1-direct", "seq": seq, "value": value }).to_string();
    let answer: serde_json::Value = serde_json::from_str(&copy::ask(address, "POST /write", &body)).unwrap();
    let answer = Answer::Confirmed { index: answer["index"].as_u64().unwrap() };
    Call { client: "r-1-direct".into(), seq, start_ns, end_ns: now_ns(), answer }
}

fn now_ns() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos().try_into().unwrap()
}
