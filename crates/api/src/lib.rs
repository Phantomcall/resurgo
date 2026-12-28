//! The status API (B6 in the PRD). The control room reads it, and nothing else: it never changes the cluster.
//!
//! - `GET /v1/status`: the protected machines and the workers.
//! - `GET /v1/recoveries`: every recovery, newest first.
//! - `GET /v1/events`: server-sent events, one per change, named by their kind.
//!
//! The answers come from a [`Source`]: [`live`], what Lifeline and virtax say now, or [`sample`]. The API asks its source
//! several times a second and works out the events by comparing each answer with the one before, so every source
//! gives the same events, and a new one shows within a second.

pub mod changes;
pub mod live;
pub mod model;
pub mod sample;

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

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
/// How long one read of the source may take. A slower one counts as no answer.
pub const READ_LIMIT: Duration = Duration::from_secs(1);
/// How old the newest answer may be. After that the API answers 503, so that a source that hangs is never shown as
/// live. Shorter than the 3 seconds after which the control room says the link is lost.
pub const FRESH_FOR: Duration = Duration::from_secs(2);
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
    /// When the source last gave a good answer.
    pub fresh_at: Option<Instant>,
    pub problem: Option<String>,
}

pub struct Hub {
    latest: watch::Sender<Latest>,
    events: broadcast::Sender<Event>,
    /// True once the API is stopping. Each event stream then ends, so that the server can stop.
    closing: watch::Sender<bool>,
}

impl Hub {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            latest: watch::Sender::new(Latest::default()),
            events: broadcast::Sender::new(EVENTS_KEPT),
            closing: watch::Sender::new(false),
        })
    }

    /// Ends every event stream, those that open later included.
    pub fn close(&self) {
        self.closing.send_replace(true);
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
        self.latest.send_replace(Latest { snapshot: Some(snapshot), fresh_at: Some(Instant::now()), problem: None });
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
        let answer = tokio::time::timeout(READ_LIMIT, source.read(now)).await.unwrap_or_else(|_| {
            Err(format!("the status API's source did not answer within {} s", READ_LIMIT.as_secs()))
        });
        hub.update(answer, now);
    }
}

/// The newest snapshot, or a 503 that says why there is none. An answer older than [`FRESH_FOR`] is none: it would
/// show the past as the present.
fn answer<T: serde::Serialize>(hub: &Hub, part: impl Fn(&Snapshot) -> &T) -> Response {
    let latest = hub.latest.borrow();
    let unavailable = |why: String| (StatusCode::SERVICE_UNAVAILABLE, why).into_response();
    let (Some(snapshot), Some(fresh_at)) = (&latest.snapshot, latest.fresh_at) else {
        return unavailable(
            latest.problem.clone().unwrap_or_else(|| "the status API is starting. Ask again in a second".into()),
        );
    };
    let age = fresh_at.elapsed();
    if age > FRESH_FOR {
        let why = latest.problem.as_deref().unwrap_or("its source stopped answering");
        return unavailable(format!("no fresh answer for {:.0} s: {why}", age.as_secs_f64()));
    }
    // A problem since a fresh answer is shown only once that answer is too old: one slow read is no outage.
    Json(part(snapshot)).into_response()
}

async fn status(State(hub): State<Arc<Hub>>) -> Response {
    answer(&hub, |snapshot| &snapshot.status)
}

async fn recoveries(State(hub): State<Arc<Hub>>) -> Response {
    answer(&hub, |snapshot| &snapshot.recoveries)
}

async fn events(State(hub): State<Arc<Hub>>) -> Sse<impl Stream<Item = Result<sse::Event, Infallible>>> {
    let closing = hub.closing.subscribe();
    let stream =
        futures_util::stream::unfold((hub.events.subscribe(), closing), |(mut events, mut closing)| async move {
            loop {
                let next = tokio::select! {
                    next = events.recv() => next,
                    _ = closing.wait_for(|closing| *closing) => return None,
                };
                match next {
                    Ok(event) => {
                        let data = serde_json::to_string(&event).expect("an event is always valid JSON");
                        let message = sse::Event::default().event(event.kind.name()).data(data);
                        return Some((Ok(message), (events, closing)));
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
