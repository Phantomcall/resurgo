//! The demo service: the machine that Resurgo protects in every test (B1 and B2 in the PRD).
//!
//! - `POST /write` saves a numbered write on disk before it answers, and a repeat of the same client and seq answers
//!   the first one's index without saving it again.
//! - `GET /log?from=0` lists the saved writes, so Quorum can see which ones survived.
//! - `GET /memory` shows a counter held only in memory. A normal restart sets it back to zero. A machine that Resurgo
//!   restores carries on from the snapshot's value, with the same `started_at`.
//! - `GET /health` answers 200 while writes are taken.
//!
//! The contract is in section 8 of the PRD.

pub mod store;

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::Result;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use tokio::time::MissedTickBehavior;

pub use store::{Entry, Store};

/// How often the counter goes up.
pub const TICK: Duration = Duration::from_millis(100);

pub struct Service {
    store: Store,
    counter: AtomicU64,
    started_at: Timestamp,
}

#[derive(Debug, Deserialize)]
pub struct WriteRequest {
    pub client: String,
    pub seq: u64,
    pub value: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Written {
    pub index: u64,
}

#[derive(Debug, Deserialize)]
struct LogQuery {
    #[serde(default)]
    from: u64,
    limit: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct MemoryAnswer {
    pub counter: u64,
    pub started_at: Timestamp,
}

impl Service {
    /// Reads the writes saved in `dir` and starts the counter. Needs a Tokio runtime.
    pub fn start(dir: &Path) -> Result<Arc<Self>> {
        let service =
            Arc::new(Self { store: Store::open(dir)?, counter: AtomicU64::new(0), started_at: Timestamp::now() });
        let ticking = Arc::downgrade(&service);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(TICK);
            // After a restore, the clock jumps. The counter must not jump with it: it shows memory, not time.
            every.set_missed_tick_behavior(MissedTickBehavior::Skip);
            every.tick().await;
            loop {
                every.tick().await;
                let Some(service) = ticking.upgrade() else { return };
                service.counter.fetch_add(1, Ordering::Relaxed);
            }
        });
        Ok(service)
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn router(self: Arc<Self>) -> Router {
        Router::new()
            .route("/write", post(write))
            .route("/log", get(log))
            .route("/memory", get(memory))
            .route("/health", get(health))
            .with_state(self)
    }
}

async fn write(State(service): State<Arc<Service>>, Json(request): Json<WriteRequest>) -> Response {
    if request.client.is_empty() {
        return (StatusCode::UNPROCESSABLE_ENTITY, "client must not be empty").into_response();
    }
    match service.store.write(request.client, request.seq, request.value).await {
        Ok(index) => Json(Written { index }).into_response(),
        // A 5xx, because the write may be on disk: the caller cannot know whether it happened.
        Err(store::Broken) => {
            (StatusCode::INTERNAL_SERVER_ERROR, "the disk failed. Restart the service").into_response()
        }
    }
}

async fn log(State(service): State<Arc<Service>>, Query(query): Query<LogQuery>) -> Json<Vec<Entry>> {
    Json(service.store.log(query.from, query.limit))
}

async fn memory(State(service): State<Arc<Service>>) -> Json<MemoryAnswer> {
    Json(MemoryAnswer { counter: service.counter.load(Ordering::Relaxed), started_at: service.started_at })
}

async fn health(State(service): State<Arc<Service>>) -> StatusCode {
    if service.store.is_broken() { StatusCode::SERVICE_UNAVAILABLE } else { StatusCode::OK }
}
