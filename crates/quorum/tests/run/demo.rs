//! The real demo service, except that it can get its memory back. Here that is only the time it started.

use std::fs;
use std::path::Path;
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::middleware::{Next, from_fn};
use axum::routing::get;
use resurgo_kv_demo::Service;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::sync::watch;

pub struct Demo {
    pub address: String,
    runtime: Runtime,
    /// Whether anybody can reach it.
    reached: watch::Sender<bool>,
}

impl Demo {
    /// Starts it from the files in `folder`. Port 0 means any free one.
    pub fn start(folder: &Path, address: &str, started_at: &str) -> Self {
        let runtime = Runtime::new().unwrap();
        let (service, listener) =
            runtime.block_on(async { (Service::start(folder).unwrap(), TcpListener::bind(address).await.unwrap()) });
        let address = listener.local_addr().unwrap().to_string();
        let memory = serde_json::json!({ "counter": 1, "started_at": started_at }).to_string();
        let router = Router::new().route("/memory", get(async || memory)).fallback_service(service.router());
        let (reached, reach) = watch::channel(true);
        // What is asked while nobody reaches it gets no answer, not even later.
        let router = router.layer(from_fn(move |request: Request, next: Next| {
            let reached = *reach.borrow();
            async move { if reached { next.run(request).await } else { std::future::pending().await } }
        }));
        runtime.spawn(async { axum::serve(listener, router).await.unwrap() });
        Self { address, runtime, reached }
    }

    pub fn reach(&self, reached: bool) {
        self.reached.send_replace(reached);
    }

    /// When this is done, it answers nobody.
    pub fn kill(self) {
        self.runtime.shutdown_timeout(Duration::from_secs(5));
    }
}

pub fn copy_files(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for file in fs::read_dir(from).unwrap() {
        let file = file.unwrap();
        fs::copy(file.path(), to.join(file.file_name())).unwrap();
    }
}
