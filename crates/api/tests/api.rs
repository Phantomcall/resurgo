use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use resurgo_api::model::{Outcome, Snapshot, Step};
use resurgo_api::sample::{CUT, STEPS, Sample, Scene};
use resurgo_api::{Hub, Source, follow};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

async fn serve(hub: Arc<Hub>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, hub.router()).into_future());
    address
}

/// Sends a GET and answers the status line, the headers in lower case, and the body.
async fn get(address: SocketAddr, path: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!("GET {path} HTTP/1.1\r\nhost: test\r\nconnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let code = head[9..12].parse().unwrap();
    (code, head.to_lowercase(), body.to_owned())
}

fn keys(value: &serde_json::Value) -> BTreeSet<&str> {
    value.as_object().unwrap().keys().map(String::as_str).collect()
}

fn set<'a>(names: &[&'a str]) -> BTreeSet<&'a str> {
    names.iter().copied().collect()
}

/// The sample at a moment in the middle of a recovery, served as it is.
async fn sample_at(scene: Scene, since_cut: i64) -> SocketAddr {
    let began = 1_798_300_000_000;
    let hub = Hub::new();
    let sample = Sample { scene, began };
    hub.update(Ok(sample.at(began + CUT + since_cut)), Timestamp::now());
    serve(hub).await
}

#[tokio::test]
async fn the_answers_have_exactly_the_fields_the_control_room_reads() {
    // In the middle of the cut, after the choice: every field has a value, and some are null.
    let address = sample_at(Scene::Cut, 10_400).await;
    let (code, head, body) = get(address, "/v1/status").await;
    assert_eq!(code, 200);
    assert!(head.contains("content-type: application/json"));
    assert!(head.contains("\r\ndate: "), "the control room compares clocks with the Date header");
    let status: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(keys(&status), set(&["machines", "workers"]));
    let machine = set(&["name", "worker", "state", "last_ready_point", "last_ready_at", "strict", "warning"]);
    for one in status["machines"].as_array().unwrap() {
        assert_eq!(keys(one), machine);
    }
    for one in status["workers"].as_array().unwrap() {
        assert_eq!(keys(one), set(&["name", "health", "power", "last_heard_at"]));
    }
    assert_eq!(status["machines"][0]["state"], "recovering");
    assert_eq!(status["machines"][2]["last_ready_point"], serde_json::Value::Null, "null, not left out");
    assert_eq!(status["workers"][0]["health"], "dead");
    assert!(status["machines"][0]["last_ready_at"].as_str().unwrap().ends_with('Z'), "times are in UTC");

    let (code, _, body) = get(address, "/v1/recoveries").await;
    assert_eq!(code, 200);
    let recoveries: serde_json::Value = serde_json::from_str(&body).unwrap();
    let recovery = &recoveries[0];
    let fields = [
        "id",
        "machine",
        "from",
        "to",
        "point",
        "result",
        "reason",
        "may_retry",
        "refused",
        "called_off",
        "restarted",
        "heard",
        "steps",
    ];
    assert_eq!(keys(recovery), set(&fields));
    assert_eq!(recovery["result"], "running");
    assert_eq!(recovery["reason"], serde_json::Value::Null);
    assert_eq!(keys(&recovery["steps"][0]), set(&["step", "at"]));
    assert_eq!(recovery["steps"][2]["step"], "choosing");
}

#[tokio::test]
async fn a_failed_recovery_says_why() {
    let address = sample_at(Scene::Stuck, 20_000).await;
    let (_, _, body) = get(address, "/v1/recoveries").await;
    let recoveries: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(recoveries[0]["result"], "failed");
    assert!(recoveries[0]["reason"].as_str().unwrap().contains("cannot confirm that worker-0 is off"));
}

#[tokio::test]
async fn without_an_answer_the_api_says_why_with_a_503() {
    let hub = Hub::new();
    let address = serve(hub.clone()).await;
    let (code, _, body) = get(address, "/v1/status").await;
    assert_eq!(code, 503);
    assert!(body.contains("starting"), "{body}");

    hub.update(Err("cannot reach virtax at 10.77.0.10".into()), Timestamp::now());
    let (code, _, body) = get(address, "/v1/recoveries").await;
    assert_eq!((code, body.as_str()), (503, "cannot reach virtax at 10.77.0.10"));

    hub.update(Ok(Snapshot::default()), Timestamp::now());
    assert_eq!(get(address, "/v1/status").await.0, 200, "it answers again once the source does");
}

/// A source that answers what the test sends it, and the last one again until the next.
struct Scripted {
    next: mpsc::UnboundedReceiver<Snapshot>,
    last: Snapshot,
}

impl Source for Scripted {
    async fn read(&mut self, _: Timestamp) -> Result<Snapshot, String> {
        while let Ok(next) = self.next.try_recv() {
            self.last = next;
        }
        Ok(self.last.clone())
    }
}

#[tokio::test]
async fn each_change_arrives_on_the_stream_within_a_second() {
    let began = 1_798_300_000_000;
    let sample = Sample { scene: Scene::Cut, began };
    let (send, next) = mpsc::unbounded_channel();
    let hub = Hub::new();
    tokio::spawn(follow(Scripted { next, last: sample.at(began + CUT + STEPS[0] - 1) }, hub.clone()));
    let address = serve(hub).await;
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut stream = TcpStream::connect(address).await.unwrap();
    stream.write_all(b"GET /v1/events HTTP/1.1\r\nhost: test\r\n\r\n").await.unwrap();
    let mut seen = String::new();
    let mut chunk = [0; 4096];
    while !seen.contains("\r\n\r\n") {
        let length = stream.read(&mut chunk).await.unwrap();
        seen.push_str(&String::from_utf8_lossy(&chunk[..length]));
    }
    assert!(seen.to_lowercase().contains("content-type: text/event-stream"), "{seen}");

    // Lifeline notices the dead worker.
    send.send(sample.at(began + CUT + STEPS[0])).unwrap();
    let waited = tokio::time::timeout(Duration::from_secs(1), async {
        while !seen.contains("event: recovery_step") || !seen.contains("event: worker_health") {
            let length = stream.read(&mut chunk).await.unwrap();
            seen.push_str(&String::from_utf8_lossy(&chunk[..length]));
        }
    })
    .await;
    assert!(waited.is_ok(), "no event within a second: {seen}");
    let data = seen.lines().find(|line| line.starts_with("data: ") && line.contains("recovery_step")).unwrap();
    let event: serde_json::Value = serde_json::from_str(&data["data: ".len()..]).unwrap();
    assert_eq!(keys(&event), set(&["at", "kind", "machine", "worker", "recovery", "detail"]));
    assert_eq!(
        (&event["kind"], &event["detail"], &event["machine"]),
        (&"recovery_step".into(), &"suspected".into(), &"shop".into())
    );
}

#[test]
fn the_sample_recovery_is_complete_by_the_end_of_its_round() {
    let began = 1_798_300_000_000;
    let snapshot = Sample { scene: Scene::Cut, began }.at(began + CUT + 30_000);
    let recovery = &snapshot.recoveries[0];
    assert_eq!(recovery.result, Outcome::Done);
    assert_eq!(recovery.steps.iter().map(|step| step.step).collect::<Vec<_>>(), Step::ALL);
}

/// Answers once, then never again, like a Lifeline or virtax that hangs.
struct Hangs {
    answered: bool,
}

impl Source for Hangs {
    async fn read(&mut self, _: Timestamp) -> Result<Snapshot, String> {
        if std::mem::replace(&mut self.answered, true) {
            std::future::pending().await
        }
        Ok(Snapshot::default())
    }
}

#[tokio::test]
async fn a_source_that_hangs_is_never_shown_as_live() {
    let hub = Hub::new();
    tokio::spawn(follow(Hangs { answered: false }, hub.clone()));
    let address = serve(hub).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(get(address, "/v1/status").await.0, 200, "its first answer is fresh");

    // Each read gives up after a second, and the last good answer is too old after two.
    tokio::time::sleep(Duration::from_millis(2_200)).await;
    let (code, _, body) = get(address, "/v1/status").await;
    assert_eq!(code, 503, "{body}");
    assert!(body.starts_with("no fresh answer for ") && body.contains("did not answer within 1 s"), "{body}");
    assert_eq!(get(address, "/v1/recoveries").await.0, 503);
}

#[tokio::test]
async fn one_slow_read_is_no_outage() {
    let hub = Hub::new();
    hub.update(Ok(Snapshot::default()), Timestamp::now());
    hub.update(Err("the source did not answer within 1 s".into()), Timestamp::now());
    assert_eq!(get(serve(hub).await, "/v1/status").await.0, 200, "the last answer is still fresh");
}

#[tokio::test]
async fn ctrl_c_stops_it_while_an_event_stream_is_open() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    drop(listener);
    let mut api = std::process::Command::new(env!("CARGO_BIN_EXE_resurgo-api"))
        .args(["--sample", "calm", "--listen", &address.to_string()])
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut stream = None;
    for _ in 0..100 {
        if let Ok(connected) = TcpStream::connect(address).await {
            stream = Some(connected);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let mut stream = stream.expect("the API never listened");
    stream.write_all(b"GET /v1/events HTTP/1.1\r\nhost: test\r\n\r\n").await.unwrap();
    let mut chunk = [0; 4096];
    let length = stream.read(&mut chunk).await.unwrap();
    assert!(String::from_utf8_lossy(&chunk[..length]).contains("text/event-stream"));

    let sent = std::process::Command::new("kill").args(["-INT", &api.id().to_string()]).status().unwrap();
    assert!(sent.success());
    let ended = tokio::task::spawn_blocking(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < deadline {
            if let Some(ended) = api.try_wait().unwrap() {
                return Some(ended);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = api.kill();
        let _ = api.wait();
        None
    })
    .await
    .unwrap();
    let ended = ended.expect("it still ran 3 seconds after Ctrl-C, with an event stream open");
    assert!(ended.success(), "it stops cleanly: {ended}");
}
