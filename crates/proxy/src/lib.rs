//! The strict mode proxy (B7 in the PRD). It sits between the clients and the protected service, and holds each reply
//! until a snapshot that covers it is ready in shared storage. Then no client is told "saved" about a write that a
//! power cut could still take away.
//!
//! It listens twice:
//!
//! - **For clients**, on any path. Each request goes to the service, and the reply is held. Reads are held too,
//!   because a read could show a write that is about to be lost.
//! - **For Lifeline**, the calls of section 8: `GET /v1/waiting`, `POST /v1/snapshot/{n}/starting`,
//!   `POST /v1/snapshot/{n}/ready` and `POST /v1/recovered`. The rules are in [`holds`].
//!
//! A client whose reply is dropped gets a 503, and one whose request never reached the service a 502. Neither is a
//! confirmation, so the client retries with the same seq, and the service ignores the repeat.

pub mod holds;

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::Router;
use axum::body::{Body, to_bytes};
use axum::extract::{Path, Request, State};
use axum::http::{HeaderMap, HeaderName, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

pub use holds::{Holds, Verdict};

/// The largest request or reply that passes. The demo service's whole log fits many times over.
const LARGEST: usize = 64 << 20;

#[derive(Clone, Debug)]
pub struct Settings {
    /// The service, such as `http://10.77.0.100:30001`: its public port, which moves with it in a recovery.
    pub target: String,
    /// How long the service may take to answer.
    pub service_timeout: Duration,
    /// How long a reply may wait for a snapshot before it is dropped. Lifeline normally takes one within a second.
    pub hold_limit: Duration,
}

pub struct Proxy {
    settings: Settings,
    /// `http://host:port`, with no path: each request's own path is added to it.
    origin: String,
    holds: Arc<Holds>,
    /// Replaced at each `recovered`: connections to the old server may never answer.
    http: Mutex<Client<HttpConnector, Full<Bytes>>>,
}

fn connections() -> Client<HttpConnector, Full<Bytes>> {
    Client::builder(TokioExecutor::new()).build_http()
}

impl Proxy {
    pub fn new(settings: Settings) -> Result<Arc<Self>> {
        let address = settings.target.trim_end_matches('/');
        let target: Uri = address.parse().with_context(|| format!("{address} is not an address"))?;
        anyhow::ensure!(target.scheme_str() == Some("http"), "the service's address has to start with http://");
        anyhow::ensure!(target.authority().is_some(), "the service's address needs a host and port");
        anyhow::ensure!(
            matches!(target.path(), "" | "/") && target.query().is_none(),
            "the service's address can't have a path: give only http://host:port"
        );
        let authority = target.authority().expect("checked above");
        let origin = format!("http://{authority}");
        Ok(Arc::new(Self { settings, origin, holds: Holds::new(), http: Mutex::new(connections()) }))
    }

    pub fn holds(&self) -> &Arc<Holds> {
        &self.holds
    }

    /// Where clients connect.
    pub fn clients(self: Arc<Self>) -> Router {
        Router::new().fallback(forward).with_state(self)
    }

    /// Where Lifeline connects. Keep it on 127.0.0.1.
    pub fn control(self: Arc<Self>) -> Router {
        Router::new()
            .route("/v1/waiting", get(waiting))
            .route("/v1/snapshot/{number}/{what}", post(snapshot))
            .route("/v1/recovered", post(recovered))
            .with_state(self)
    }
}

/// Headers that belong to one connection, not to the request or reply.
fn hop_by_hop(name: &HeaderName) -> bool {
    [
        header::CONNECTION,
        header::HOST,
        header::CONTENT_LENGTH,
        header::TRANSFER_ENCODING,
        header::TE,
        header::TRAILER,
        header::UPGRADE,
        header::PROXY_AUTHORIZATION,
        header::PROXY_AUTHENTICATE,
    ]
    .contains(name)
        || name.as_str() == "keep-alive"
}

fn copy(from: &HeaderMap, to: &mut HeaderMap) {
    for (name, value) in from.iter().filter(|(name, _)| !hop_by_hop(name)) {
        to.append(name, value.clone());
    }
}

fn refuse(code: StatusCode, why: &str) -> Response {
    (code, format!("{why}\n")).into_response()
}

async fn forward(State(proxy): State<Arc<Proxy>>, request: Request) -> Response {
    let (parts, body) = request.into_parts();
    let Ok(body) = to_bytes(body, LARGEST).await else {
        return refuse(StatusCode::PAYLOAD_TOO_LARGE, "the request is too large or was cut off");
    };
    let path = parts.uri.path_and_query().map_or("/", |path| path.as_str());
    let mut upstream = hyper::Request::builder().method(parts.method.clone()).uri(format!("{}{path}", proxy.origin));
    copy(&parts.headers, upstream.headers_mut().expect("the request builder has no error yet"));
    let Ok(upstream) = upstream.body(Full::new(body)) else {
        return refuse(StatusCode::BAD_REQUEST, "this request can't be passed on");
    };

    // A recovery after this moment makes the reply suspect: it may come from the old copy.
    let generation = proxy.holds.generation();
    let http = proxy.http.lock().unwrap_or_else(PoisonError::into_inner).clone();
    let asked = async {
        let answer = http.request(upstream).await?;
        let (parts, body) = answer.into_parts();
        let body = body.collect().await?.to_bytes();
        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((parts, body))
    };
    let asked = async {
        tokio::select! {
            answer = tokio::time::timeout(proxy.settings.service_timeout, asked) => Some(answer),
            // The old server may never answer, and its reply would be dropped anyway.
            () = proxy.holds.replaced(generation) => None,
        }
    };
    let Some(answer) = asked.await else {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "another copy of the service took over. Retry with the same seq",
        );
    };
    let (parts, body) = match answer {
        Ok(Ok(answer)) => answer,
        Ok(Err(error)) => {
            tracing::debug!(%error, "the service could not be asked");
            return refuse(StatusCode::BAD_GATEWAY, "the service could not be reached. Retry with the same seq");
        }
        Err(_) => {
            return refuse(StatusCode::GATEWAY_TIMEOUT, "the service did not answer in time. Retry with the same seq");
        }
    };

    let Some(mut ticket) = proxy.holds.hold(generation) else {
        return refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "another copy of the service took over. Retry with the same seq",
        );
    };
    match tokio::time::timeout(proxy.settings.hold_limit, ticket.verdict()).await {
        Ok(Verdict::Release) => {
            let mut reply = Response::new(Body::from(body));
            *reply.status_mut() = parts.status;
            copy(&parts.headers, reply.headers_mut());
            reply
        }
        Ok(Verdict::Drop) => {
            refuse(StatusCode::SERVICE_UNAVAILABLE, "another copy of the service took over. Retry with the same seq")
        }
        Err(_) => refuse(
            StatusCode::SERVICE_UNAVAILABLE,
            "no snapshot covered this reply in time, so it was not sent. Is Lifeline running? Retry with the same seq",
        ),
    }
}

async fn waiting(State(proxy): State<Arc<Proxy>>) -> StatusCode {
    proxy.holds.waiting().await;
    StatusCode::OK
}

async fn snapshot(State(proxy): State<Arc<Proxy>>, Path((number, what)): Path<(String, String)>) -> Response {
    let Ok(number) = number.parse::<u64>() else {
        return refuse(StatusCode::BAD_REQUEST, "the snapshot's number has to be a whole number");
    };
    match what.as_str() {
        "starting" => {
            proxy.holds.starting(number);
            tracing::debug!(number, "snapshot starting");
        }
        "ready" => {
            let released = proxy.holds.ready(number);
            tracing::debug!(number, released, "snapshot ready");
        }
        _ => return refuse(StatusCode::NOT_FOUND, "use /starting or /ready"),
    }
    StatusCode::NO_CONTENT.into_response()
}

async fn recovered(State(proxy): State<Arc<Proxy>>) -> StatusCode {
    // Before the held replies are dropped, so that a request sent after that uses a new connection.
    *proxy.http.lock().unwrap_or_else(PoisonError::into_inner) = connections();
    let dropped = proxy.holds.recovered();
    tracing::info!(dropped, "another copy may have taken over: dropped every held reply");
    StatusCode::NO_CONTENT
}
