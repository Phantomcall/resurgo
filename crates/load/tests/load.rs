use std::collections::{BTreeMap, BTreeSet};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use resurgo_kv_demo::Service;
use resurgo_load::{Call, Outcome, Plan, Totals, run};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

fn plan(target: String, clients: usize, timeout: Duration) -> Plan {
    Plan { target, run: "r-test".into(), clients, prefix: "c".into(), timeout, value_bytes: 16, pause: Duration::ZERO }
}

/// The demo service on a free port.
async fn service() -> (Arc<Service>, SocketAddr, tempfile::TempDir) {
    let data = tempfile::tempdir().unwrap();
    let service = Service::start(data.path()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, service.clone().router()).into_future());
    (service, address, data)
}

/// A server that reads each whole request, then sends `reply`, or nothing, and closes the connection.
async fn answering(reply: Option<&'static str>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = Vec::new();
            let mut chunk = [0; 4096];
            // The client sends a JSON body, so the request is whole once its closing brace is in.
            while !request.ends_with(b"}") {
                match stream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(length) => request.extend_from_slice(&chunk[..length]),
                }
            }
            if let Some(reply) = reply {
                let _ = stream.write_all(reply.as_bytes()).await;
            }
        }
    });
    address
}

/// Waits until the service has stored this many writes. Each is synced to disk, so how long that takes depends on the disk.
async fn until_stored(service: &Service, writes: usize) {
    let enough = async {
        while service.store().log(0, None).len() < writes {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(60), enough).await.expect("too few writes in a minute");
}

/// Runs the clients for `how_long` and answers their totals and history.
async fn load_for(plan: Plan, how_long: Duration) -> (Totals, Vec<Call>) {
    load_until(plan, tokio::time::sleep(how_long)).await
}

/// Runs the clients until `enough` is over and answers their totals and history.
async fn load_until(plan: Plan, enough: impl Future<Output = ()>) -> (Totals, Vec<Call>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.jsonl");
    let (stopping, stop) = watch::channel(false);
    let running = tokio::spawn(run(plan, std::fs::File::create(&path).unwrap(), stop));
    enough.await;
    stopping.send(true).unwrap();
    let totals = running.await.unwrap().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    (totals, text.lines().map(|line| serde_json::from_str(line).unwrap()).collect())
}

#[tokio::test]
async fn every_confirmed_write_is_in_the_service_with_its_index() {
    let (service, address, _data) = service().await;
    let plan = plan(format!("http://{address}"), 4, Duration::from_secs(5));
    let (totals, calls) = load_until(plan, until_stored(&service, 40)).await;
    assert!(totals.ok >= 40, "{totals:?}");
    assert_eq!((totals.failed, totals.unknown), (0, 0));
    assert_eq!(calls.len() as u64, totals.ok, "one line per call");

    let log = service.store().log(0, None);
    assert_eq!(log.len() as u64, totals.ok);
    let mut next = BTreeMap::new();
    for call in &calls {
        assert_eq!(call.run, "r-test");
        assert!(call.client.starts_with("r-test-c"), "{}", call.client);
        assert!(call.start_ns <= call.end_ns);
        let seq = next.entry(call.client.clone()).or_insert(1);
        assert_eq!(call.seq, *seq, "{} writes its numbers in order, one at a time", call.client);
        *seq += 1;
        let entry = &log[call.index.unwrap() as usize];
        assert_eq!((&entry.client, entry.seq), (&call.client, call.seq));
        assert!(entry.value.starts_with(&format!("{}-{}-", call.client, call.seq)));
        assert_eq!(entry.value.len(), 16);
    }
    assert_eq!(next.len(), 4);
}

#[tokio::test]
async fn a_pause_is_random_and_comes_after_a_confirmed_write() {
    let (_service, address, _data) = service().await;
    let pause = Duration::from_millis(200);
    let plan = Plan { pause, ..plan(format!("http://{address}"), 8, Duration::from_secs(5)) };
    let (totals, calls) = load_for(plan, Duration::from_secs(1)).await;
    assert_eq!((totals.failed, totals.unknown), (0, 0));
    let mut ended = BTreeMap::new();
    let mut waits = Vec::new();
    for call in &calls {
        if let Some(end) = ended.insert(call.client.clone(), call.end_ns) {
            waits.push(Duration::from_nanos(call.start_ns - end));
        }
    }
    assert!(waits.len() >= 8, "{waits:?}");
    assert!(waits.iter().any(|&wait| wait < pause / 2) && waits.iter().any(|&wait| wait > pause / 2), "{waits:?}");
}

#[tokio::test]
async fn nothing_listening_is_failed_and_the_same_seq_is_tried_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let (totals, calls) =
        load_for(plan(format!("http://{address}"), 1, Duration::from_secs(1)), Duration::from_millis(300)).await;
    assert!(totals.failed >= 2 && totals.ok == 0 && totals.unknown == 0, "{totals:?}");
    assert!(calls.iter().all(|call| call.seq == 1 && call.result == Outcome::Failed && call.index.is_none()));
    // It waits between tries, up to half a second, so it doesn't hammer a server that is down.
    assert!(totals.failed < 15, "{totals:?}");
}

#[tokio::test]
async fn a_call_that_times_out_is_unknown() {
    // Takes the connection and the request, and never answers.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let mut open = Vec::new();
        while let Ok((stream, _)) = listener.accept().await {
            open.push(stream);
        }
    });
    let (totals, calls) =
        load_for(plan(format!("http://{address}"), 1, Duration::from_millis(100)), Duration::from_millis(350)).await;
    assert!(totals.unknown >= 2 && totals.ok == 0 && totals.failed == 0, "{totals:?}");
    assert!(calls.iter().all(|call| call.seq == 1 && call.result == Outcome::Unknown));
    assert!(calls.iter().all(|call| call.end_ns - call.start_ns >= 100_000_000), "each waited the whole timeout");
}

#[tokio::test]
async fn a_bad_address_is_refused_before_anything_starts() {
    let (_stopping, stop) = watch::channel(false);
    let error = run(plan("https://example".into(), 1, Duration::from_secs(1)), std::io::sink(), stop.clone()).await;
    assert!(error.unwrap_err().to_string().contains("http://"));
    let error = run(plan("http://127.0.0.1:1".into(), 0, Duration::from_secs(1)), std::io::sink(), stop).await;
    assert!(error.unwrap_err().to_string().contains("client"));
}

#[tokio::test]
async fn a_second_run_on_the_same_service_stores_every_write_it_confirms() {
    let (service, address, _data) = service().await;
    let mut confirmed = 0;
    for run_id in ["r-one", "r-two"] {
        let plan = Plan { run: run_id.into(), ..plan(format!("http://{address}"), 2, Duration::from_secs(5)) };
        let (totals, calls) = load_for(plan, Duration::from_millis(200)).await;
        assert!(totals.ok > 0);
        confirmed += totals.ok;
        let log = service.store().log(0, None);
        for call in &calls {
            let entry = &log[call.index.unwrap() as usize];
            assert_eq!((&entry.client, entry.seq), (&call.client, call.seq), "{run_id}'s write is stored as its own");
        }
    }
    assert_eq!(
        service.store().log(0, None).len() as u64,
        confirmed,
        "no write of the second run was taken for a repeat"
    );
}

#[tokio::test]
async fn a_connection_lost_after_the_request_is_unknown() {
    // The request arrived, so the service may have written it before the connection broke.
    let address = answering(None).await;
    let (totals, calls) =
        load_for(plan(format!("http://{address}"), 1, Duration::from_secs(5)), Duration::from_millis(300)).await;
    assert!(totals.unknown >= 2 && totals.ok == 0 && totals.failed == 0, "{totals:?}");
    assert!(calls.iter().all(|call| call.seq == 1 && call.result == Outcome::Unknown && call.index.is_none()));
}

#[tokio::test]
async fn a_server_error_is_unknown_even_with_an_index() {
    // A 5xx can come after the write is on disk, as when the disk fails during the sync.
    let reply = "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 11\r\nconnection: close\r\n\r\n{\"index\":7}";
    let address = answering(Some(reply)).await;
    let (totals, calls) =
        load_for(plan(format!("http://{address}"), 1, Duration::from_secs(5)), Duration::from_millis(300)).await;
    assert!(totals.unknown >= 2 && totals.ok == 0 && totals.failed == 0, "{totals:?}");
    assert!(calls.iter().all(|call| call.seq == 1 && call.result == Outcome::Unknown && call.index.is_none()));
}

#[tokio::test]
async fn a_request_turned_down_is_failed() {
    let reply = "HTTP/1.1 422 Unprocessable Entity\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    let address = answering(Some(reply)).await;
    let (totals, calls) =
        load_for(plan(format!("http://{address}"), 1, Duration::from_secs(5)), Duration::from_millis(300)).await;
    assert!(totals.failed >= 2 && totals.ok == 0 && totals.unknown == 0, "{totals:?}");
    assert!(calls.iter().all(|call| call.seq == 1 && call.result == Outcome::Failed));
}

#[tokio::test]
async fn sigterm_stops_the_clients_without_losing_a_call() {
    let (service, address, _data) = service().await;
    let dir = tempfile::tempdir().unwrap();
    let history = dir.path().join("history.jsonl");
    let mut load = std::process::Command::new(env!("CARGO_BIN_EXE_resurgo-load"))
        .args(["--target", &address.to_string(), "--run", "r-term", "--clients", "8"])
        .arg("--out")
        .arg(&history)
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    until_stored(&service, 80).await;
    let killed = std::process::Command::new("kill").args(["-TERM", &load.id().to_string()]).status().unwrap();
    assert!(killed.success());
    // A program that ignores SIGTERM never ends, so the test gives up on it instead of waiting forever.
    let ended = tokio::task::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            if let Some(ended) = load.try_wait().unwrap() {
                return Some(ended);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = load.kill();
        let _ = load.wait();
        None
    })
    .await
    .unwrap();
    let ended = ended.expect("it still ran 10 seconds after SIGTERM");
    assert!(ended.success(), "it stops cleanly: {ended}");

    let text = std::fs::read_to_string(&history).unwrap();
    let calls: Vec<Call> = text.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    let logged: BTreeSet<_> = calls.iter().map(|call| (call.client.clone(), call.seq)).collect();
    let stored = service.store().log(0, None);
    let missing: Vec<_> = stored.iter().filter(|entry| !logged.contains(&(entry.client.clone(), entry.seq))).collect();
    assert!(
        missing.is_empty(),
        "{} stored writes are not in the history, such as {:?}",
        missing.len(),
        missing.first()
    );
}
