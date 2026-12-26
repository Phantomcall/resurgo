//! The status API (B6 in the PRD). The control room reads it, and nothing else: it never changes the cluster.
//!
//! - `GET /v1/status`: the protected machines and the workers.
//! - `GET /v1/recoveries`: every recovery, newest first.
//! - `GET /v1/events`: server-sent events, one per change, named by their kind.
//!
//! The answers come from a [`Source`]: sample data for now, Lifeline's own state later. The API asks its source
//! several times a second and works out the events by comparing each answer with the one before, so every source
//! gives the same events, and a new one shows within a second.

pub mod changes;
pub mod model;
pub mod sample;

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::sse::{self, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use futures_util::Stream;
use jiff::Timestamp;
use tokio::sync::{broadcast, watch};

use crate::model::{Event, Snapshot};

/// How often the API asks its source.
pub const ASK_EVERY: Duration = Duration::from_millis(200);
/// Events kept for a slow reader of the stream. One that falls further behind misses some, but the control room asks
/// for the whole status every second anyway.
const EVENTS_KEPT: usize = 256;

/// Where the answers come from.
pub trait Source: Send + 'static {
    /// Everything known at `now`. An error is shown to the control room as it is, so say what to do about it.
    fn read(&mut self, now: Timestamp) -> impl Future<Output = Result<Snapshot, String>> + Send;
}

impl Source for sample::Sample {
    async fn read(&mut self, now: Timestamp) -> Result<Snapshot, String> {
        Ok(self.at(now.as_millisecond()))
    }
}

/// The newest answer, and why there is none when the source failed.
#[derive(Clone, Debug, Default)]
pub struct Latest {
    pub snapshot: Option<Snapshot>,
    pub problem: Option<String>,
}

pub struct Hub {
    latest: watch::Sender<Latest>,
    events: broadcast::Sender<Event>,
}

impl Hub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { latest: watch::Sender::new(Latest::default()), events: broadcast::Sender::new(EVENTS_KEPT) })
    }

    /// Takes a new answer from the source, and sends an event for each change since the last good one.
    pub fn update(&self, answer: Result<Snapshot, String>, now: Timestamp) {
        let snapshot = match answer {
            Ok(snapshot) => snapshot,
            Err(problem) => {
                self.latest.send_modify(|latest| latest.problem = Some(problem));
                return;
            }
        };
        let before = self.latest.borrow().snapshot.clone();
        if let Some(before) = before {
            for event in changes::changes(&before, &snapshot, now) {
                // Nobody listening is fine.
                let _ = self.events.send(event);
            }
        }
        self.latest.send_replace(Latest { snapshot: Some(snapshot), problem: None });
    }

    pub fn router(self: Arc<Self>) -> Router {
        Router::new()
            .route("/v1/status", get(status))
            .route("/v1/recoveries", get(recoveries))
            .route("/v1/events", get(events))
            .with_state(self)
    }
}

/// Asks `source` every [`ASK_EVERY`] and passes each answer to `hub`. Runs until the hub is gone.
pub async fn follow(mut source: impl Source, hub: Arc<Hub>) {
    let mut every = tokio::time::interval(ASK_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        every.tick().await;
        let now = Timestamp::now();
        let answer = source.read(now).await;
        hub.update(answer, now);
    }
}

/// The newest snapshot, or a 503 that says why there is none.
fn answer<T: serde::Serialize>(hub: &Hub, part: impl Fn(&Snapshot) -> &T) -> Response {
    let latest = hub.latest.borrow();
    match (&latest.problem, &latest.snapshot) {
        (Some(problem), _) => (StatusCode::SERVICE_UNAVAILABLE, problem.clone()).into_response(),
        (None, Some(snapshot)) => Json(part(snapshot)).into_response(),
        (None, None) => {
            (StatusCode::SERVICE_UNAVAILABLE, "the status API is starting. Ask again in a second").into_response()
        }
    }
}

async fn status(State(hub): State<Arc<Hub>>) -> Response {
    answer(&hub, |snapshot| &snapshot.status)
}

async fn recoveries(State(hub): State<Arc<Hub>>) -> Response {
    answer(&hub, |snapshot| &snapshot.recoveries)
}

async fn events(State(hub): State<Arc<Hub>>) -> Sse<impl Stream<Item = Result<sse::Event, Infallible>>> {
    let stream = futures_util::stream::unfold(hub.events.subscribe(), |mut events| async move {
        loop {
            match events.recv().await {
                Ok(event) => {
                    let data = serde_json::to_string(&event).expect("an event is always valid JSON");
                    return Some((Ok(sse::Event::default().event(event.kind.name()).data(data)), events));
                }
                Err(broadcast::error::RecvError::Lagged(missed)) => {
                    tracing::warn!(missed, "a reader of /v1/events fell behind and missed some events");
                }
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    });
    // A comment every 15 seconds keeps tunnels and proxies from closing a quiet stream.
    Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
}
