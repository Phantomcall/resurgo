use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use resurgo_kv_demo::{Entry, MemoryAnswer, Service, TICK, Written};
use serde::de::DeserializeOwned;
use tower::ServiceExt;

async fn call(service: &Arc<Service>, method: &str, path: &str, body: &str) -> (StatusCode, Vec<u8>) {
    let request = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json")
        .body(Body::from(body.to_owned()))
        .unwrap();
    let answer = service.clone().router().oneshot(request).await.unwrap();
    let status = answer.status();
    (status, answer.into_body().collect().await.unwrap().to_bytes().to_vec())
}

async fn get<T: DeserializeOwned>(service: &Arc<Service>, path: &str) -> T {
    let (status, body) = call(service, "GET", path, "").await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice(&body).unwrap()
}

async fn write(service: &Arc<Service>, client: &str, seq: u64, value: &str) -> u64 {
    let body = serde_json::json!({ "client": client, "seq": seq, "value": value }).to_string();
    let (status, body) = call(service, "POST", "/write", &body).await;
    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
    serde_json::from_slice::<Written>(&body).unwrap().index
}

/// Starts the service again on `dir`, once the stopped one's writer thread has let go of the folder.
async fn restart(dir: &std::path::Path) -> Arc<Service> {
    for _ in 0..100 {
        match Service::start(dir) {
            Ok(service) => return service,
            Err(error) if error.to_string().contains("another copy") => tokio::time::sleep(TICK / 10).await,
            Err(error) => panic!("{error:#}"),
        }
    }
    panic!("the stopped service still holds {}", dir.display());
}

#[tokio::test]
async fn the_same_request_twice_is_stored_once() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::start(dir.path()).unwrap();
    assert_eq!(write(&service, "c1", 1, "a").await, 0);
    assert_eq!(write(&service, "c1", 2, "b").await, 1);
    assert_eq!(write(&service, "c2", 1, "c").await, 2);
    // A retry gets the first index, even with another value, and nothing is added.
    assert_eq!(write(&service, "c1", 1, "a").await, 0);
    assert_eq!(write(&service, "c1", 1, "changed").await, 0);
    let log: Vec<Entry> = get(&service, "/log?from=0").await;
    let seen: Vec<_> =
        log.iter().map(|entry| (entry.index, entry.client.as_str(), entry.seq, entry.value.as_str())).collect();
    assert_eq!(seen, [(0, "c1", 1, "a"), (1, "c1", 2, "b"), (2, "c2", 1, "c")]);
}

#[tokio::test]
async fn the_log_starts_where_asked() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::start(dir.path()).unwrap();
    for seq in 1..=5 {
        write(&service, "c1", seq, "v").await;
    }
    let indexes = |log: Vec<Entry>| log.into_iter().map(|entry| entry.index).collect::<Vec<_>>();
    assert_eq!(indexes(get(&service, "/log").await), [0, 1, 2, 3, 4]);
    assert_eq!(indexes(get(&service, "/log?from=3").await), [3, 4]);
    assert_eq!(indexes(get(&service, "/log?from=1&limit=2").await), [1, 2]);
    assert_eq!(indexes(get(&service, "/log?from=99").await), Vec::<u64>::new());
}

#[tokio::test]
async fn writes_and_repeats_survive_a_restart_but_the_counter_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let first = Service::start(dir.path()).unwrap();
    write(&first, "c1", 1, "a").await;
    write(&first, "c1", 2, "b").await;
    tokio::time::sleep(TICK * 4).await;
    let before: MemoryAnswer = get(&first, "/memory").await;
    assert!(before.counter >= 2, "the counter goes up by itself: {}", before.counter);
    drop(first);

    let second = restart(dir.path()).await;
    let after: MemoryAnswer = get(&second, "/memory").await;
    assert!(after.counter < before.counter, "a restart sets the counter back");
    assert!(after.started_at > before.started_at);
    assert_eq!(write(&second, "c1", 2, "b").await, 1, "it still knows the request");
    assert_eq!(write(&second, "c1", 3, "c").await, 2);
}

#[tokio::test]
async fn a_write_cut_off_by_a_crash_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let first = Service::start(dir.path()).unwrap();
    write(&first, "c1", 1, "a").await;
    drop(first);
    let file = dir.path().join("writes.jsonl");
    let mut bytes = fs::read(&file).unwrap();
    let good = bytes.len();
    bytes.extend_from_slice(br#"{"index":1,"client":"c1","se"#);
    fs::write(&file, bytes).unwrap();

    let second = restart(dir.path()).await;
    assert_eq!(fs::read(&file).unwrap().len(), good, "the cut-off line is removed");
    assert_eq!(write(&second, "c1", 2, "b").await, 1);
    let log: Vec<Entry> = get(&second, "/log").await;
    assert_eq!(log.len(), 2);
}

#[tokio::test]
async fn damage_in_the_middle_stops_the_service() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("writes.jsonl");
    let good = r#"{"index":0,"client":"c1","seq":1,"value":"a"}"#;
    fs::write(&file, format!("{good}\nnot json\n{good}\n")).unwrap();
    let error = format!("{:#}", Service::start(dir.path()).err().unwrap());
    assert!(error.contains("line 2 is damaged"), "{error}");

    let twice = format!("{good}\n{}\n", good.replace(r#""index":0"#, r#""index":1"#));
    fs::write(&file, twice).unwrap();
    let error = format!("{:#}", Service::start(dir.path()).err().unwrap());
    assert!(error.contains("repeats client c1 and seq 1"), "{error}");
}

#[tokio::test]
async fn a_damaged_last_line_with_its_newline_stops_the_service() {
    // The newline went to disk with the rest of the line, so that write was confirmed. Dropping it would lose it.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("writes.jsonl");
    let good = r#"{"index":0,"client":"c1","seq":1,"value":"a"}"#;
    let saved = format!("{good}\n{{\"index\":1,\"client\":\"c1\",\"se\n");
    fs::write(&file, &saved).unwrap();
    let error = format!("{:#}", Service::start(dir.path()).err().unwrap());
    assert!(error.contains("line 2 is damaged"), "{error}");
    assert_eq!(fs::read_to_string(&file).unwrap(), saved, "nothing is removed");
}

#[tokio::test]
async fn a_second_copy_on_the_same_folder_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let first = Service::start(dir.path()).unwrap();
    let error = format!("{:#}", Service::start(dir.path()).err().unwrap());
    assert!(error.contains("another copy of the service is using"), "{error}");
    write(&first, "c1", 1, "a").await;
    drop(first);
    let second = restart(dir.path()).await;
    assert_eq!(write(&second, "c1", 1, "a").await, 0, "the folder is free again once the first copy stopped");
}

#[tokio::test]
async fn many_writes_at_once_get_one_index_each() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::start(dir.path()).unwrap();
    let mut tasks = Vec::new();
    for client in 0..20 {
        for seq in 0..25 {
            let service = service.clone();
            // Every request is sent twice, so repeats arrive in the same batch as their first copy.
            for _ in 0..2 {
                let service = service.clone();
                tasks.push(tokio::spawn(async move {
                    (client, seq, write(&service, &format!("c{client}"), seq, "v").await)
                }));
            }
        }
    }
    let mut answers = std::collections::BTreeMap::new();
    for task in tasks {
        let (client, seq, index) = task.await.unwrap();
        let first = *answers.entry((client, seq)).or_insert(index);
        assert_eq!(first, index, "both copies of c{client} {seq} get the same index");
    }
    let indexes: BTreeSet<u64> = answers.values().copied().collect();
    assert_eq!(indexes, (0..500).collect(), "500 writes, numbered without gaps");
    let log: Vec<Entry> = get(&service, "/log").await;
    assert_eq!(log.len(), 500);
}

#[tokio::test]
async fn bad_requests_are_refused_and_health_answers() {
    let dir = tempfile::tempdir().unwrap();
    let service = Service::start(dir.path()).unwrap();
    let (status, _) = call(&service, "POST", "/write", r#"{"client":"","seq":1,"value":"a"}"#).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _) = call(&service, "POST", "/write", r#"{"client":"c1"}"#).await;
    assert!(status.is_client_error());
    assert_eq!(call(&service, "GET", "/health", "").await.0, StatusCode::OK);
    let log: Vec<Entry> = get(&service, "/log").await;
    assert!(log.is_empty(), "nothing refused is saved");
}
