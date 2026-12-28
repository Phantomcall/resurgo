//! One copy of the real demo service, which can be killed or left alive in secret.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use resurgo_kv_demo::Service;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::sync::oneshot;

use crate::door::Door;

pub struct Copy {
    pub address: String,
    service: Arc<Service>,
    /// While this is held, the service takes new connections.
    listening: Option<oneshot::Sender<()>>,
    /// Everything the service does runs in here, so that ending it ends the service, open connections included.
    runtime: Runtime,
}

impl Copy {
    /// Starts the service from the files in `folder`. Port 0 means any free one.
    pub fn start(folder: &Path, address: &str) -> Self {
        let runtime = Runtime::new().unwrap();
        let (service, listener) =
            runtime.block_on(async { (Service::start(folder).unwrap(), TcpListener::bind(address).await.unwrap()) });
        let address = listener.local_addr().unwrap().to_string();
        let router = service.clone().router();
        let (listening, close) = oneshot::channel();
        runtime.spawn(async { axum::serve(Door::new(listener, close), router).await.unwrap() });
        Self { address, service, listening: Some(listening), runtime }
    }

    /// Like a power cut: when this is done, it answers nobody.
    pub fn kill(self) {
        self.runtime.shutdown_timeout(Duration::from_secs(5));
    }

    /// Like a worker that is wrongly believed to be dead: it takes no new connections, but keeps those it has.
    pub fn stop_listening(mut self) -> Self {
        self.listening = None;
        while TcpStream::connect(&self.address).is_ok() {
            std::thread::sleep(Duration::from_millis(1));
        }
        self
    }

    /// Waits until this copy has 40 more writes than now.
    pub fn wait_for_more_writes(&self) {
        let writes = || self.service.store().log(0, None).len();
        let (enough, begun) = (writes() + 40, Instant::now());
        while writes() < enough {
            assert!(begun.elapsed() < Duration::from_secs(20), "the clients don't write to this copy");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Sends one request and gives back the body of the answer. `what` is such as "GET /memory".
pub fn ask(address: &str, what: &str, body: &str) -> String {
    let mut stream = TcpStream::connect(address).unwrap();
    let length = body.len();
    let head = "Connection: close\r\nContent-Type: application/json";
    write!(stream, "{what} HTTP/1.1\r\nHost: {address}\r\n{head}\r\nContent-Length: {length}\r\n\r\n{body}").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200"), "{what}: {answer}");
    body.into()
}
