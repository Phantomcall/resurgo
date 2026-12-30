//! Strict mode: a proxy in front of the service sees to it that no confirmed write is lost (sections 4 and 8 of the PRD).
//! It tells a new copy again what came after its snapshot, or it holds every reply until a snapshot covers it. These are
//! the calls Lifeline makes to it.

use std::pin::Pin;

use anyhow::{Context, Result};
use http_body_util::{BodyExt, Empty};
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Call {
    /// Answered once the next snapshot should not wait for its turn.
    Waiting,
    /// The snapshot with this number is about to start. What the proxy has let through by now is in it.
    Starting(u64),
    /// That snapshot is in shared storage.
    Ready(u64),
    /// That snapshot will never be there.
    Failed(u64),
    /// Which snapshots a new copy could catch up from: a list, or `null` when this proxy holds replies instead.
    Covered,
    /// The machine with this id takes over. From now on nobody may reach the service.
    Recovering(String),
    /// That machine runs from the snapshot with this number, and the public port leads to it. Answered with what it
    /// [heard](Heard) again, once it has caught up. Without a number, a person went back to an old snapshot on purpose.
    CaughtUp(String, Option<u64>),
    /// Lifeline has started, so another copy may have taken over before: drop every reply still held.
    Recovered,
}

/// What a new copy was told again, because its snapshot was older.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heard {
    pub writes: u64,
    /// How many of them it answered in another way than the old copy had. Those clients know something that is not true.
    pub differed: u64,
}

/// With the text of the answer.
pub type Answered<'a> = Pin<Box<dyn Future<Output = Result<String, String>> + Send + 'a>>;

pub trait Proxy: Send + Sync {
    fn send(&self, call: Call) -> Answered<'_>;
}

/// Reads an answer of the proxy.
pub fn read<T: serde::de::DeserializeOwned>(answer: &str) -> Result<T, String> {
    serde_json::from_str(answer).map_err(|error| format!("the strict proxy's answer makes no sense: {error}"))
}

pub struct Http {
    address: String,
    client: Client<HttpConnector, Empty<Bytes>>,
}

impl Http {
    pub fn new(address: &str) -> Result<Self> {
        let address = address.trim_end_matches('/').to_owned();
        let uri: Uri = address.parse().with_context(|| format!("{address} is no address for the strict proxy"))?;
        anyhow::ensure!(uri.scheme_str() == Some("http"), "the strict proxy's address has to start with http://");
        Ok(Self { address, client: Client::builder(TokioExecutor::new()).build_http() })
    }
}

impl Proxy for Http {
    fn send(&self, call: Call) -> Answered<'_> {
        let (method, path) = match call {
            Call::Waiting => (Method::GET, "/v1/waiting".to_owned()),
            Call::Starting(number) => (Method::POST, format!("/v1/snapshot/{number}/starting")),
            Call::Ready(number) => (Method::POST, format!("/v1/snapshot/{number}/ready")),
            Call::Failed(number) => (Method::POST, format!("/v1/snapshot/{number}/failed")),
            Call::Covered => (Method::GET, "/v1/covered".to_owned()),
            Call::Recovering(copy) => (Method::POST, format!("/v1/recovering/{copy}")),
            Call::CaughtUp(copy, Some(number)) => (Method::POST, format!("/v1/recovered/{copy}/{number}")),
            Call::CaughtUp(copy, None) => (Method::POST, format!("/v1/recovered/{copy}/none")),
            Call::Recovered => (Method::POST, "/v1/recovered".to_owned()),
        };
        Box::pin(async move {
            let request = Request::builder().method(method).uri(format!("{}{path}", self.address));
            let request = request.body(Empty::new()).map_err(|error| error.to_string())?;
            let answer = self.client.request(request).await.map_err(|error| format!("{}: {error}", self.address))?;
            let status = answer.status();
            let body = answer.into_body().collect().await.map_err(|error| error.to_string())?.to_bytes();
            let text = String::from_utf8_lossy(&body).trim().to_owned();
            if status.is_success() { Ok(text) } else { Err(format!("{path} was answered with {status}: {text}")) }
        })
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// The paths are a contract with the proxy.
    #[tokio::test]
    async fn the_calls_are_those_in_the_prd() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy = Http::new(&format!("http://{}/", listener.local_addr().unwrap())).unwrap();
        let answers = [["204 No Content"; 7].as_slice(), &["200 OK"; 2], &["404 Not Found"]].concat();
        let server = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut head = [0; 1024];
                let length = stream.read(&mut head).await.unwrap();
                let head = String::from_utf8_lossy(&head[..length]).into_owned();
                asked.push(head.lines().next().unwrap().to_owned());
                let answer = format!("HTTP/1.1 {answer}\r\nconnection: close\r\n\r\n");
                stream.write_all(answer.as_bytes()).await.unwrap();
            }
            asked
        });
        let copy = || "mch_2".to_owned();
        for call in [
            Call::Recovered,
            Call::Starting(412),
            Call::Ready(412),
            Call::Failed(412),
            Call::Recovering(copy()),
            Call::CaughtUp(copy(), Some(412)),
            Call::CaughtUp(copy(), None),
            Call::Covered,
            Call::Waiting,
        ] {
            proxy.send(call).await.unwrap();
        }
        assert!(proxy.send(Call::Ready(413)).await.unwrap_err().contains("404"));
        let asked = [
            "POST /v1/recovered HTTP/1.1",
            "POST /v1/snapshot/412/starting HTTP/1.1",
            "POST /v1/snapshot/412/ready HTTP/1.1",
            "POST /v1/snapshot/412/failed HTTP/1.1",
            "POST /v1/recovering/mch_2 HTTP/1.1",
            "POST /v1/recovered/mch_2/412 HTTP/1.1",
            "POST /v1/recovered/mch_2/none HTTP/1.1",
            "GET /v1/covered HTTP/1.1",
            "GET /v1/waiting HTTP/1.1",
            "POST /v1/snapshot/413/ready HTTP/1.1",
        ];
        assert_eq!(server.await.unwrap(), asked);
        assert!(proxy.send(Call::Recovered).await.is_err(), "nobody is there any more");
        assert!(Http::new("127.0.0.1:7700").is_err() && Http::new("https://proxy").is_err());
    }
}
