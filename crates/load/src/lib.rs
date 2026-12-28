//! Load clients (B4 in the PRD). Each client writes numbered records to the demo service, one at a time, and logs every
//! call as one JSON line in the test history (section 8).
//!
//! - A client sends seq n+1 only once seq n is confirmed. So if a client's write survived, all its earlier ones were
//!   confirmed before it, which is what promise 2 ("no holes") checks.
//! - A call that fails or times out is sent again with the same seq. The service ignores the repeat if the first one
//!   got through, so retrying is safe.
//! - Each attempt is its own line. `ok` means confirmed. `failed` means the write certainly did not happen: the
//!   connection was refused, or the service turned the request down. Everything else, a timeout included, is
//!   `unknown`: the write may or may not have happened.
//! - Clients are named after the run, such as `r-0012-c1`. The service ignores a repeat of a client's seq, so a second
//!   run with the same names would have its writes taken for repeats: confirmed, but never stored.
//! - `start_ns` and `end_ns` are nanoseconds since 1970 on this computer's clock, so that they line up with the faults
//!   Quorum logs on the same host.

use std::hash::{BuildHasher, RandomState};
use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::header::CONTENT_TYPE;
use hyper::{Request, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, watch};

/// The first pause after a call that did not succeed. It doubles each time, up to `MOST_PAUSE`.
const FIRST_PAUSE: Duration = Duration::from_millis(20);
const MOST_PAUSE: Duration = Duration::from_millis(500);

/// One line of the test history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub run: String,
    pub client: String,
    pub seq: u64,
    pub op: Op,
    pub start_ns: u64,
    pub end_ns: u64,
    pub result: Outcome,
    /// The index the service gave the write. Only for `ok`.
    pub index: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Op {
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok,
    Failed,
    Unknown,
}

#[derive(Clone, Debug)]
pub struct Plan {
    /// The service's address, such as `http://10.77.0.100:30001`.
    pub target: String,
    pub run: String,
    pub clients: usize,
    /// Clients are called `<run>-<prefix>1`, `<run>-<prefix>2` and so on.
    pub prefix: String,
    /// How long one call may take before it counts as unknown.
    pub timeout: Duration,
    /// How long each written value is.
    pub value_bytes: usize,
    /// The longest wait after a confirmed write. Each wait is random. Without one, strict mode makes every client write at
    /// the same moment, just before a snapshot, and a proxy that releases replies too early goes unnoticed.
    pub pause: Duration,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub ok: u64,
    pub failed: u64,
    pub unknown: u64,
}

impl Totals {
    fn add(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Ok => self.ok += 1,
            Outcome::Failed => self.failed += 1,
            Outcome::Unknown => self.unknown += 1,
        }
    }
}

impl std::ops::AddAssign for Totals {
    fn add_assign(&mut self, other: Self) {
        self.ok += other.ok;
        self.failed += other.failed;
        self.unknown += other.unknown;
    }
}

/// Runs the clients until `stop` turns true or its sender is dropped. Each client finishes the call it is making, so
/// every call that reached the service is in the history.
pub async fn run(plan: Plan, history: impl Write + Send + 'static, stop: watch::Receiver<bool>) -> Result<Totals> {
    let target = plan.target.trim_end_matches('/');
    let uri: Uri = format!("{target}/write").parse().with_context(|| format!("{target} is not an address"))?;
    anyhow::ensure!(uri.scheme_str() == Some("http"), "the address has to start with http://");
    anyhow::ensure!(plan.clients > 0, "at least one client is needed");
    anyhow::ensure!(!plan.run.is_empty(), "the run needs an id: it goes in every client's name");

    let (lines, written) = mpsc::unbounded_channel();
    let writer = std::thread::spawn(move || keep(history, written));
    let http: Client<HttpConnector, Full<Bytes>> = Client::builder(TokioExecutor::new()).build_http();
    let plan = Arc::new(plan);
    let mut clients = Vec::new();
    for number in 1..=plan.clients {
        let name = client_name(&plan.run, &plan.prefix, number);
        clients.push(tokio::spawn(client(name, plan.clone(), uri.clone(), http.clone(), lines.clone(), stop.clone())));
    }
    drop(lines);
    let mut totals = Totals::default();
    for client in clients {
        totals += client.await.context("a client crashed")?;
    }
    let kept = tokio::task::spawn_blocking(move || writer.join()).await?;
    kept.map_err(|_| anyhow::anyhow!("the history writer crashed"))?.context("cannot write the history")?;
    Ok(totals)
}

/// A client's name has the run's id in it, so that no two runs share a client and seq.
pub fn client_name(run: &str, prefix: &str, number: usize) -> String {
    format!("{run}-{prefix}{number}")
}

/// Writes the history, and flushes whenever no line is waiting.
fn keep(history: impl Write, mut written: mpsc::UnboundedReceiver<Call>) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(history);
    while let Some(call) = written.blocking_recv() {
        serde_json::to_writer(&mut out, &call)?;
        out.write_all(b"\n")?;
        if written.is_empty() {
            out.flush()?;
        }
    }
    out.flush()
}

/// A random number from 0 to 1. The standard library gives each `RandomState` other keys.
fn chance() -> f64 {
    RandomState::new().hash_one(0) as f64 / u64::MAX as f64
}

fn stopped(stop: &watch::Receiver<bool>) -> bool {
    *stop.borrow() || stop.has_changed().is_err()
}

async fn client(
    name: String,
    plan: Arc<Plan>,
    uri: Uri,
    http: Client<HttpConnector, Full<Bytes>>,
    lines: mpsc::UnboundedSender<Call>,
    mut stop: watch::Receiver<bool>,
) -> Totals {
    let mut totals = Totals::default();
    let mut seq = 1;
    let mut pause = Duration::ZERO;
    while !stopped(&stop) {
        let body = serde_json::json!({ "client": name, "seq": seq, "value": value(&name, seq, plan.value_bytes) });
        let request = Request::post(uri.clone())
            .header(CONTENT_TYPE, "application/json")
            .body(Full::new(Bytes::from(body.to_string())))
            .expect("the request is always valid");
        let start_ns = now_ns();
        let (result, index) = attempt(&http, request, plan.timeout).await;
        let end_ns = now_ns();
        totals.add(result);
        let call =
            Call { run: plan.run.clone(), client: name.clone(), seq, op: Op::Write, start_ns, end_ns, result, index };
        if lines.send(call).is_err() {
            break;
        }
        if result == Outcome::Ok {
            seq += 1;
            pause = Duration::ZERO;
        } else {
            pause = (pause * 2).clamp(FIRST_PAUSE, MOST_PAUSE);
        }
        let wait = if result == Outcome::Ok { plan.pause.mul_f64(chance()) } else { pause };
        if !wait.is_zero() {
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                _ = stop.changed() => {}
            }
        }
    }
    totals
}

async fn attempt(
    http: &Client<HttpConnector, Full<Bytes>>,
    request: Request<Full<Bytes>>,
    limit: Duration,
) -> (Outcome, Option<u64>) {
    let call = async {
        let answer = match http.request(request).await {
            Ok(answer) => answer,
            // Nothing was sent, so nothing can have been written.
            Err(error) if error.is_connect() => return (Outcome::Failed, None),
            Err(_) => return (Outcome::Unknown, None),
        };
        let status = answer.status();
        // The service checks a request before it writes anything.
        if status.is_client_error() {
            return (Outcome::Failed, None);
        }
        let Ok(body) = answer.into_body().collect().await else { return (Outcome::Unknown, None) };
        #[derive(Deserialize)]
        struct Written {
            index: u64,
        }
        match serde_json::from_slice::<Written>(&body.to_bytes()) {
            Ok(written) if status.is_success() => (Outcome::Ok, Some(written.index)),
            _ => (Outcome::Unknown, None),
        }
    };
    tokio::time::timeout(limit, call).await.unwrap_or((Outcome::Unknown, None))
}

/// `<client>-<seq>-`, padded with `x` to `bytes`, so that a value says where it came from.
fn value(client: &str, seq: u64, bytes: usize) -> String {
    let mut value = format!("{client}-{seq}-");
    let pad = bytes.saturating_sub(value.len());
    value.extend(std::iter::repeat_n('x', pad));
    value
}

fn now_ns() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_nanos() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_matches_the_prd() {
        let call = Call {
            run: "r-0012".into(),
            client: "c1".into(),
            seq: 42,
            op: Op::Write,
            start_ns: 1,
            end_ns: 2,
            result: Outcome::Unknown,
            index: None,
        };
        let line = serde_json::to_string(&call).unwrap();
        assert_eq!(
            line,
            r#"{"run":"r-0012","client":"c1","seq":42,"op":"write","start_ns":1,"end_ns":2,"result":"unknown","index":null}"#
        );
        assert_eq!(serde_json::from_str::<Call>(&line).unwrap(), call);
    }

    #[test]
    fn a_value_says_where_it_came_from() {
        assert_eq!(value("c1", 7, 12), "c1-7-xxxxxxx");
        assert_eq!(value("c1", 7, 0), "c1-7-");
    }
}
