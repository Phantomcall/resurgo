use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::routing::any;
use resurgo_proxy::{Limits, Proxy, Settings};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, router).into_future());
    address
}

/// Answers each request with its method, path and body. `/slow` waits 300 ms first, `/refuse` answers 422.
async fn service() -> SocketAddr {
    serve(Router::new().fallback(any(|request: Request| async move {
        let (parts, body) = request.into_parts();
        let body = axum::body::to_bytes(body, 1 << 20).await.unwrap();
        if parts.uri.path() == "/slow" {
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        let code = if parts.uri.path() == "/refuse" { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::OK };
        let echo = format!("{} {} {}", parts.method, parts.uri, String::from_utf8_lossy(&body));
        (code, [("x-from", "service")], echo)
    })))
    .await
}

struct Running {
    proxy: Arc<Proxy>,
    clients: SocketAddr,
    control: SocketAddr,
}

async fn proxy_to(target: SocketAddr, hold_limit: Duration) -> Running {
    let limits = Limits { patience: hold_limit, ..Limits::default() };
    let settings =
        Settings { target: format!("http://{target}"), service_timeout: Duration::from_secs(5), hold: true, limits };
    let proxy = Proxy::new(settings).unwrap();
    let clients = serve(proxy.clone().clients()).await;
    let control = serve(proxy.clone().control()).await;
    Running { proxy, clients, control }
}

/// Sends a request and answers the status code, the headers in lower case, and the body.
async fn send(address: SocketAddr, method: &str, path: &str, body: &str) -> (u16, String, String) {
    let mut stream = TcpStream::connect(address).await.unwrap();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nhost: test\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).await.unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    (head[9..12].parse().unwrap(), head.to_lowercase(), body.to_owned())
}

fn client(
    running: &Running,
    method: &'static str,
    path: &'static str,
    body: &'static str,
) -> JoinHandle<(u16, String, String)> {
    let address = running.clients;
    tokio::spawn(async move { send(address, method, path, body).await })
}

async fn lifeline(running: &Running, call: &str) -> u16 {
    let method = if call == "/v1/waiting" { "GET" } else { "POST" };
    send(running.control, method, call, "").await.0
}

/// Waits until the proxy holds `count` replies that no snapshot covers yet.
async fn until_held(running: &Running, count: usize) {
    for _ in 0..200 {
        if running.proxy.holds().unwrap().count().without_number == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    panic!("never held {count}: {:?}", running.proxy.holds().unwrap().count());
}

async fn still_waiting(reply: &JoinHandle<(u16, String, String)>) -> bool {
    tokio::time::sleep(Duration::from_millis(100)).await;
    !reply.is_finished()
}

#[tokio::test]
async fn a_reply_goes_out_only_once_its_snapshot_is_ready() {
    let running = proxy_to(service().await, Duration::from_secs(30)).await;
    let reply = client(&running, "POST", "/write?x=1", r#"{"client":"c1","seq":1}"#);
    until_held(&running, 1).await;
    assert!(still_waiting(&reply).await, "the service answered, but no snapshot covers it yet");

    assert_eq!(lifeline(&running, "/v1/snapshot/412/starting").await, 204);
    assert!(still_waiting(&reply).await, "the snapshot has begun, but isn't ready");

    assert_eq!(lifeline(&running, "/v1/snapshot/412/ready").await, 204);
    let (code, head, body) = reply.await.unwrap();
    assert_eq!(code, 200);
    assert_eq!(body, r#"POST /write?x=1 {"client":"c1","seq":1}"#, "method, path, query and body pass unchanged");
    assert!(head.contains("x-from: service"), "the service's headers pass too");
}

#[tokio::test]
async fn a_reply_that_comes_after_the_snapshot_began_waits_for_the_next() {
    let running = proxy_to(service().await, Duration::from_secs(30)).await;
    let reply = client(&running, "POST", "/slow", "{}");
    tokio::time::sleep(Duration::from_millis(50)).await;
    // The request is with the service when snapshot 1 begins, so its write may not be in it.
    assert_eq!(lifeline(&running, "/v1/snapshot/1/starting").await, 204);
    until_held(&running, 1).await;
    assert_eq!(lifeline(&running, "/v1/snapshot/1/ready").await, 204);
    assert!(still_waiting(&reply).await, "snapshot 1 doesn't cover it");

    assert_eq!(lifeline(&running, "/v1/snapshot/2/starting").await, 204);
    assert_eq!(lifeline(&running, "/v1/snapshot/2/ready").await, 204);
    assert_eq!(reply.await.unwrap().0, 200);
}

#[tokio::test]
async fn a_recovery_drops_held_replies_and_replies_still_on_their_way() {
    let running = proxy_to(service().await, Duration::from_secs(30)).await;
    let held = client(&running, "POST", "/write", "{}");
    until_held(&running, 1).await;
    lifeline(&running, "/v1/snapshot/5/starting").await;
    let coming = client(&running, "POST", "/slow", "{}");
    tokio::time::sleep(Duration::from_millis(50)).await;

    assert_eq!(lifeline(&running, "/v1/recovered").await, 204);
    let (code, _, body) = held.await.unwrap();
    assert_eq!(code, 503);
    assert!(body.contains("Retry with the same seq"), "{body}");
    // Its request went to the service before the recovery, so the reply is dropped as soon as it comes, not held.
    let (code, _, body) = tokio::time::timeout(Duration::from_secs(2), coming).await.expect("dropped at once").unwrap();
    assert_eq!(code, 503);
    assert!(body.contains("another copy of the service took over"), "{body}");
    assert_eq!(running.proxy.holds().unwrap().count().held, 0);
    assert_eq!(lifeline(&running, "/v1/snapshot/5/ready").await, 204, "a late ready changes nothing");
}

#[tokio::test]
async fn a_refusal_from_the_service_is_held_too_and_passes_unchanged() {
    let running = proxy_to(service().await, Duration::from_secs(30)).await;
    let reply = client(&running, "POST", "/refuse", "{}");
    until_held(&running, 1).await;
    lifeline(&running, "/v1/snapshot/9/starting").await;
    lifeline(&running, "/v1/snapshot/9/ready").await;
    assert_eq!(reply.await.unwrap().0, 422);
}

#[tokio::test]
async fn a_service_that_is_down_is_a_502_at_once_and_nothing_is_held() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gone = listener.local_addr().unwrap();
    drop(listener);
    let running = proxy_to(gone, Duration::from_secs(30)).await;
    let (code, _, body) = tokio::time::timeout(Duration::from_secs(2), send(running.clients, "POST", "/write", "{}"))
        .await
        .expect("it doesn't wait for a snapshot");
    assert_eq!(code, 502, "{body}");
    assert_eq!(running.proxy.holds().unwrap().count().held, 0);
}

#[tokio::test]
async fn a_reply_that_no_snapshot_covers_in_time_is_not_sent() {
    let running = proxy_to(service().await, Duration::from_millis(200)).await;
    let (code, _, body) = send(running.clients, "GET", "/memory", "").await;
    assert_eq!(code, 503);
    assert!(body.contains("Is Lifeline running?"), "{body}");
    assert_eq!(running.proxy.holds().unwrap().count().held, 0);
}

#[tokio::test]
async fn waiting_answers_once_a_reply_is_held() {
    let running = proxy_to(service().await, Duration::from_secs(30)).await;
    let control = running.control;
    let asked = tokio::spawn(async move { send(control, "GET", "/v1/waiting", "").await.0 });
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!asked.is_finished(), "nothing is held yet");
    let _reply = client(&running, "GET", "/log?from=0", "");
    let code = tokio::time::timeout(Duration::from_secs(2), asked).await.expect("a held reply answers it").unwrap();
    assert_eq!(code, 200);
}

#[tokio::test]
async fn lifelines_calls_are_those_of_the_prd() {
    let running = proxy_to(service().await, Duration::from_secs(30)).await;
    assert_eq!(lifeline(&running, "/v1/recovered").await, 204);
    assert_eq!(lifeline(&running, "/v1/snapshot/1798325468987/starting").await, 204);
    assert_eq!(lifeline(&running, "/v1/snapshot/1798325468987/ready").await, 204);
    assert_eq!(lifeline(&running, "/v1/snapshot/abc/ready").await, 400);
    assert_eq!(lifeline(&running, "/v1/snapshot/1/later").await, 404);
    assert_eq!(send(running.control, "GET", "/v1/recovered", "").await.0, 405);
}

#[test]
fn the_service_address_is_only_a_host_and_port() {
    let settings = |target: &str| Settings {
        target: target.into(),
        service_timeout: Duration::from_secs(1),
        hold: true,
        limits: Limits::default(),
    };
    assert!(Proxy::new(settings("http://10.77.0.100:30001")).is_ok());
    assert!(Proxy::new(settings("http://10.77.0.100:30001/")).is_ok());
    assert!(Proxy::new(settings("http://10.77.0.100:30001/api")).is_err());
    assert!(Proxy::new(settings("https://10.77.0.100:30001")).is_err());
    assert!(Proxy::new(settings("10.77.0.100:30001")).is_err());
}

/// After a power cut the old server says nothing, not even that a connection is closed.
#[tokio::test]
async fn a_recovery_gives_up_the_connections_to_the_old_server() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let copy = Arc::new(AtomicUsize::new(0));
    tokio::spawn({
        let copy = copy.clone();
        async move {
            loop {
                let (mut stream, _) = listener.accept().await.unwrap();
                let (copy, born) = (copy.clone(), copy.load(Ordering::SeqCst));
                tokio::spawn(async move {
                    let mut buffer = [0; 4096];
                    while stream.read(&mut buffer).await.is_ok_and(|read| read > 0) {
                        if copy.load(Ordering::SeqCst) != born {
                            std::future::pending::<()>().await;
                        }
                        stream.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok").await.unwrap();
                    }
                });
            }
        }
    });
    let running = proxy_to(address, Duration::from_secs(30)).await;
    let first = [client(&running, "GET", "/", ""), client(&running, "GET", "/", ""), client(&running, "GET", "/", "")];
    until_held(&running, 3).await;
    lifeline(&running, "/v1/snapshot/1/starting").await;
    lifeline(&running, "/v1/snapshot/1/ready").await;
    for reply in first {
        assert_eq!(reply.await.unwrap().0, 200);
    }

    copy.store(1, Ordering::SeqCst);
    let stuck = client(&running, "GET", "/", "");
    assert!(still_waiting(&stuck).await, "it went to the old server");
    assert_eq!(lifeline(&running, "/v1/recovered").await, 204);
    let quick = Duration::from_secs(2);
    assert_eq!(tokio::time::timeout(quick, stuck).await.expect("given up at once").unwrap().0, 503);
    let _next = client(&running, "GET", "/", "");
    tokio::time::timeout(quick, until_held(&running, 1)).await.expect("the new copy answers");
}
