//! The strict mode proxy (B7 in the PRD). It sits between the clients and the protected service, on another server than
//! the one that may die, and keeps strict mode's promise: no write that a client was told is saved is ever lost.
//!
//! It can do that in two ways:
//!
//! - **By catching up** ([`catch_up`]), which is what it does unless told otherwise. It remembers every write since the
//!   last snapshots and tells a new copy all of it again. Answers go out at once, and clients stay connected.
//! - **By holding** ([`holds`]), for a service that does not give the same answers to the same writes. It holds each
//!   reply until a snapshot that covers it is ready, and drops those that a recovery overtook.
//!
//! It listens twice: for clients, on any path, and for Lifeline, with the calls of section 8.

pub mod catch_up;
pub mod holds;
pub mod service;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::extract::{Path, Request, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};

pub use catch_up::{CatchUp, Limits};
pub use holds::{Holds, Verdict};
use service::{Kept, Service, Silence, refuse, uncertain};

#[derive(Clone, Debug)]
pub struct Settings {
    /// The service, such as `http://10.77.0.100:30001`: its public port, which moves with it in a recovery.
    pub target: String,
    /// How long the service may take to answer.
    pub service_timeout: Duration,
    /// Hold every reply until a snapshot covers it, instead of catching up.
    pub hold: bool,
    pub limits: Limits,
}

/// How it keeps the promise.
enum Way {
    CatchUp(CatchUp),
    Hold(Arc<Holds>),
}

pub struct Proxy {
    service: Arc<Service>,
    /// How long a client may wait. A recovery normally takes a few seconds.
    patience: Duration,
    way: Way,
}

impl Proxy {
    /// Needs a Tokio runtime.
    pub fn new(settings: Settings) -> Result<Arc<Self>> {
        let service = Arc::new(Service::new(&settings.target, settings.service_timeout)?);
        let patience = settings.limits.patience;
        let way = if settings.hold {
            Way::Hold(Holds::new())
        } else {
            Way::CatchUp(CatchUp::start(service.clone(), settings.limits))
        };
        Ok(Arc::new(Self { service, patience, way }))
    }

    /// What is held, when it holds.
    pub fn holds(&self) -> Option<&Arc<Holds>> {
        match &self.way {
            Way::Hold(holds) => Some(holds),
            Way::CatchUp(_) => None,
        }
    }

    /// Where clients connect.
    pub fn clients(self: Arc<Self>) -> Router {
        Router::new().fallback(forward).with_state(self)
    }

    /// Where Lifeline connects. Keep it on 127.0.0.1.
    pub fn control(self: Arc<Self>) -> Router {
        Router::new()
            .route("/v1/waiting", get(waiting))
            .route("/v1/covered", get(covered))
            .route("/v1/snapshot/{number}/{what}", post(snapshot))
            .route("/v1/recovering/{copy}", post(recovering))
            .route("/v1/recovered/{copy}/{snapshot}", post(caught_up))
            .route("/v1/recovered", post(recovered))
            .with_state(self)
    }
}

const REPLACED: &str = "another copy of the service took over. Retry with the same seq";

async fn forward(State(proxy): State<Arc<Proxy>>, request: Request) -> Response {
    let request = match Kept::read(request).await {
        Ok(request) => request,
        Err(refused) => return refused,
    };
    match &proxy.way {
        Way::CatchUp(log) => log.answer(request).await,
        Way::Hold(holds) => held(&proxy, holds, request).await,
    }
}

/// Asks the service, and holds its reply until a snapshot covers it.
async fn held(proxy: &Proxy, holds: &Arc<Holds>, request: Kept) -> Response {
    // A recovery after this moment makes the reply suspect: it may come from the old copy.
    let generation = holds.generation();
    let answer = tokio::select! {
        answer = proxy.service.ask(&request) => answer,
        // The old server may never answer, and its reply would be dropped anyway.
        () = holds.replaced(generation) => return refuse(StatusCode::SERVICE_UNAVAILABLE, REPLACED),
    };
    let reply = match answer {
        Ok(reply) => reply,
        Err(silence @ (Silence::NotSent | Silence::Broken | Silence::TooLate)) => return uncertain(silence),
    };
    let Some(mut ticket) = holds.hold(generation) else {
        return refuse(StatusCode::SERVICE_UNAVAILABLE, REPLACED);
    };
    match tokio::time::timeout(proxy.patience, ticket.verdict()).await {
        Ok(Verdict::Release) => reply.into(),
        Ok(Verdict::Drop) => refuse(StatusCode::SERVICE_UNAVAILABLE, REPLACED),
        Err(_) => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "no snapshot covered this reply in time, so it was not sent. Is Lifeline running? Retry with the same seq",
        ),
    }
}

/// Answers once the next snapshot should not wait for its turn.
async fn waiting(State(proxy): State<Arc<Proxy>>) -> StatusCode {
    match &proxy.way {
        Way::CatchUp(log) => log.waiting().await,
        Way::Hold(holds) => holds.waiting().await,
    }
    StatusCode::OK
}

/// The snapshots that a new copy can catch up from, or `null` when this proxy holds replies instead.
async fn covered(State(proxy): State<Arc<Proxy>>) -> Response {
    let body = match &proxy.way {
        Way::CatchUp(log) => format!("{:?}\n", log.covered().await),
        Way::Hold(_) => "null\n".to_owned(),
    };
    ([("content-type", "application/json")], body).into_response()
}

async fn snapshot(State(proxy): State<Arc<Proxy>>, Path((number, what)): Path<(String, String)>) -> Response {
    let Ok(number) = number.parse::<u64>() else {
        return refuse(StatusCode::BAD_REQUEST, "the snapshot's number has to be a whole number");
    };
    match (&proxy.way, what.as_str()) {
        (Way::CatchUp(log), "starting") => {
            if !log.starting(number).await {
                return refuse(StatusCode::CONFLICT, "a newer snapshot has begun, or another copy is taking over");
            }
        }
        (Way::CatchUp(log), "ready") => log.ready(number),
        (Way::CatchUp(log), "failed") => log.failed(number),
        (Way::Hold(holds), "starting") => holds.starting(number),
        (Way::Hold(holds), "ready") => {
            let released = holds.ready(number);
            tracing::debug!(number, released, "replies released");
        }
        // The next snapshot covers what this one should have.
        (Way::Hold(_), "failed") => {}
        _ => return refuse(StatusCode::NOT_FOUND, "use /starting, /ready or /failed"),
    }
    tracing::debug!(number, "snapshot {what}");
    StatusCode::NO_CONTENT.into_response()
}

/// Lifeline is about to lead the public port to another copy.
async fn recovering(State(proxy): State<Arc<Proxy>>, Path(copy): Path<String>) -> StatusCode {
    if let Way::CatchUp(log) = &proxy.way {
        log.recovering(&copy).await;
    }
    StatusCode::NO_CONTENT
}

/// The public port leads to that copy. Answers once it has caught up, with what it heard again.
async fn caught_up(State(proxy): State<Arc<Proxy>>, Path((copy, snapshot)): Path<(String, String)>) -> Response {
    let log = match &proxy.way {
        Way::CatchUp(log) => log,
        Way::Hold(holds) => {
            drop_held(&proxy, holds);
            return ([("content-type", "application/json")], "null\n").into_response();
        }
    };
    let snapshot = match snapshot.parse() {
        Ok(number) => Some(number),
        Err(_) if snapshot == "none" => None,
        Err(_) => return refuse(StatusCode::BAD_REQUEST, "the snapshot has to be a whole number, or none"),
    };
    match log.recovered(&copy, snapshot).await {
        Ok(heard) => {
            let body = format!("{{\"writes\":{},\"differed\":{}}}\n", heard.writes, heard.differed);
            ([("content-type", "application/json")], body).into_response()
        }
        Err(why) => refuse(StatusCode::CONFLICT, &why),
    }
}

/// A Lifeline that has just started does not know whether another copy took over before. Held replies may then be of
/// the old one. The log knows by itself.
async fn recovered(State(proxy): State<Arc<Proxy>>) -> StatusCode {
    if let Way::Hold(holds) = &proxy.way {
        drop_held(&proxy, holds);
    }
    StatusCode::NO_CONTENT
}

fn drop_held(proxy: &Proxy, holds: &Holds) {
    // Before the held replies are dropped, so that a request sent after that uses a new connection.
    proxy.service.renew();
    let dropped = holds.recovered();
    tracing::info!(dropped, "another copy may have taken over: dropped every held reply");
}
