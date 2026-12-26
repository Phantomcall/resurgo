use std::collections::BTreeMap;
use std::time::Duration;

use resurgo_kv_demo::Service;
use resurgo_load::{Call, Outcome, Plan, Totals, run};
use tokio::net::TcpListener;
use tokio::sync::watch;

fn plan(target: String, clients: usize, timeout: Duration) -> Plan {
    Plan { target, run: "r-test".into(), clients, prefix: "c".into(), timeout, value_bytes: 16 }
}

/// Runs the clients for `how_long` and answers their totals and history.
async fn load_for(plan: Plan, how_long: Duration) -> (Totals, Vec<Call>) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("history.jsonl");
    let (stopping, stop) = watch::channel(false);
    let running = tokio::spawn(run(plan, std::fs::File::create(&path).unwrap(), stop));
    tokio::time::sleep(how_long).await;
    stopping.send(true).unwrap();
    let totals = running.await.unwrap().unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    (totals, text.lines().map(|line| serde_json::from_str(line).unwrap()).collect())
}

#[tokio::test]
async fn every_confirmed_write_is_in_the_service_with_its_index() {
    let data = tempfile::tempdir().unwrap();
    let service = Service::start(data.path()).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, service.clone().router()).into_future());

    let (totals, calls) =
        load_for(plan(format!("http://{address}"), 4, Duration::from_secs(5)), Duration::from_millis(500)).await;
    assert!(totals.ok > 20, "{totals:?}");
    assert_eq!((totals.failed, totals.unknown), (0, 0));
    assert_eq!(calls.len() as u64, totals.ok, "one line per call");

    let log = service.store().log(0, None);
    assert_eq!(log.len() as u64, totals.ok);
    let mut next = BTreeMap::new();
    for call in &calls {
        assert_eq!(call.run, "r-test");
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
