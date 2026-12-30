//! The protected service, as the proxy asks it.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::{Body, to_bytes};
use axum::extract::Request;
use axum::http::{HeaderMap, HeaderName, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

/// The largest request or reply that passes. The demo service's whole log fits many times over.
const LARGEST: usize = 64 << 20;
/// For a connection to the service. On a cluster it needs about a millisecond. A try that comes before the public port
/// has moved is lost, so the next one has to come soon.
const CONNECT: Duration = Duration::from_millis(200);

type Connections = Client<HttpConnector, Full<Bytes>>;

/// A request kept whole, so that it can be sent more than once.
#[derive(Clone, Debug)]
pub struct Kept {
    pub method: Method,
    pub path: String,
    headers: HeaderMap,
    pub body: Bytes,
}

impl Kept {
    /// Reads a client's request to its end, or answers what to tell that client.
    pub async fn read(request: Request) -> Result<Self, Response> {
        let (parts, body) = request.into_parts();
        let Ok(body) = to_bytes(body, LARGEST).await else {
            return Err(refuse(StatusCode::PAYLOAD_TOO_LARGE, "the request is too large or was cut off"));
        };
        let path = parts.uri.path_and_query().map_or("/", |path| path.as_str()).to_owned();
        let mut headers = HeaderMap::new();
        copy(&parts.headers, &mut headers);
        Ok(Self { method: parts.method, path, headers, body })
    }

    /// Whether HTTP promises that this request changes nothing.
    pub fn only_reads(&self) -> bool {
        self.method.is_safe()
    }

    /// About how much memory it takes to keep.
    pub fn bytes(&self) -> usize {
        let headers: usize = self.headers.iter().map(|(name, value)| name.as_str().len() + value.len()).sum();
        self.path.len() + headers + self.body.len()
    }
}

/// The service's answer, read to its end.
#[derive(Clone, Debug)]
pub struct Reply {
    pub status: StatusCode,
    headers: HeaderMap,
    pub body: Bytes,
}

impl From<Reply> for Response {
    fn from(reply: Reply) -> Self {
        let mut response = Response::new(Body::from(reply.body));
        *response.status_mut() = reply.status;
        copy(&reply.headers, response.headers_mut());
        response
    }
}

/// Why the service gave no answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Silence {
    /// It cannot be reached, so the request was certainly not carried out.
    NotSent,
    /// The connection broke, so the request may have been carried out.
    Broken,
    /// The same, after waiting for as long as an answer may take.
    TooLate,
}

pub struct Service {
    /// `http://host:port`, with no path: each request's own path is added to it.
    origin: String,
    /// `host:port`.
    address: String,
    answers_within: Duration,
    /// Replaced when another copy takes over: connections to the old server may never answer.
    http: Mutex<Connections>,
}

fn connections() -> Connections {
    let mut connector = HttpConnector::new();
    connector.set_nodelay(true);
    connector.set_connect_timeout(Some(CONNECT));
    Client::builder(TokioExecutor::new()).build(connector)
}

impl Service {
    pub fn new(target: &str, answers_within: Duration) -> Result<Self> {
        let target = target.trim_end_matches('/');
        let uri: Uri = target.parse().with_context(|| format!("{target} is not an address"))?;
        anyhow::ensure!(uri.scheme_str() == Some("http"), "the service's address has to start with http://");
        anyhow::ensure!(uri.authority().is_some(), "the service's address needs a host and port");
        anyhow::ensure!(
            matches!(uri.path(), "" | "/") && uri.query().is_none(),
            "the service's address can't have a path: give only http://host:port"
        );
        let authority = uri.authority().expect("checked above");
        let address = format!("{}:{}", authority.host(), authority.port_u16().unwrap_or(80));
        let origin = format!("http://{authority}");
        Ok(Self { origin, address, answers_within, http: Mutex::new(connections()) })
    }

    /// Gives up every connection there is. New requests make new ones.
    pub fn renew(&self) {
        *self.http.lock().unwrap_or_else(PoisonError::into_inner) = connections();
    }

    /// Sends a request once.
    pub async fn ask(&self, kept: &Kept) -> Result<Reply, Silence> {
        let mut request = hyper::Request::builder().method(&kept.method).uri(format!("{}{}", self.origin, kept.path));
        copy(&kept.headers, request.headers_mut().expect("the request builder has no error yet"));
        let request = request.body(Full::new(kept.body.clone())).expect("it was a valid request when it came in");
        let http = self.http.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let asked = async {
            let answer = http.request(request).await.map_err(|error| {
                tracing::debug!(%error, "the service could not be asked");
                if error.is_connect() { Silence::NotSent } else { Silence::Broken }
            })?;
            let (parts, body) = answer.into_parts();
            let body = body.collect().await.map_err(|_| Silence::Broken)?.to_bytes();
            Ok(Reply { status: parts.status, headers: parts.headers, body })
        };
        timeout(self.answers_within, asked).await.unwrap_or(Err(Silence::TooLate))
    }

    /// Whether the machine takes a new connection. A server without power does not.
    pub async fn is_there(&self) -> bool {
        matches!(timeout(CONNECT, TcpStream::connect(&self.address)).await, Ok(Ok(_)))
    }

    /// As [`Service::ask`], but a server that is gone is waited for, however long that takes. Whoever calls this stops
    /// waiting once another copy takes over. An error means that the machine is there and its service failed.
    pub async fn insist(&self, kept: &Kept) -> Result<Reply, Silence> {
        const PAUSE: Duration = Duration::from_millis(50);
        loop {
            match self.ask(kept).await {
                Err(Silence::NotSent) => sleep(PAUSE).await,
                Err(silence) => {
                    // It may have been carried out, so it must not be sent to the same copy again.
                    while !self.is_there().await {
                        sleep(PAUSE).await;
                    }
                    return Err(silence);
                }
                answer => return answer,
            }
        }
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

pub fn refuse(code: StatusCode, why: &str) -> Response {
    (code, format!("{why}\n")).into_response()
}

/// What a client is told when its request may or may not have been carried out.
pub fn uncertain(silence: Silence) -> Response {
    match silence {
        Silence::NotSent => {
            refuse(StatusCode::BAD_GATEWAY, "the service could not be reached. Retry with the same seq")
        }
        Silence::Broken => refuse(
            StatusCode::BAD_GATEWAY,
            "the service broke the connection off, so this may have happened. Retry with the same seq",
        ),
        Silence::TooLate => {
            refuse(StatusCode::GATEWAY_TIMEOUT, "the service did not answer in time. Retry with the same seq")
        }
    }
}
