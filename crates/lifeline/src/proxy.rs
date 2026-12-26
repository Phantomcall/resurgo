//! Strict mode: a proxy in front of the service holds every reply until a snapshot covers it (sections 4 and 8 of the
//! PRD). These are the calls Lifeline makes to it.

use std::pin::Pin;

use anyhow::{Context, Result};
use http_body_util::Empty;
use hyper::body::Bytes;
use hyper::{Method, Request, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    /// Answered once a reply is being held.
    Waiting,
    /// The snapshot with this number is about to start. It covers every reply held by now.
    Starting(u64),
    /// That snapshot is in shared storage: release the replies it covers.
    Ready(u64),
    /// Another copy may have taken over: drop every reply still held.
    Recovered,
}

pub type Answered<'a> = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>>;

pub trait Proxy: Send + Sync {
    fn send(&self, call: Call) -> Answered<'_>;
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
            Call::Recovered => (Method::POST, "/v1/recovered".to_owned()),
        };
        Box::pin(async move {
            let request = Request::builder().method(method).uri(format!("{}{path}", self.address));
            let request = request.body(Empty::new()).map_err(|error| error.to_string())?;
            let answer = self.client.request(request).await.map_err(|error| format!("{}: {error}", self.address))?;
            let status = answer.status();
            if status.is_success() { Ok(()) } else { Err(format!("{path} was answered with {status}")) }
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
        let answers = ["204 No Content", "204 No Content", "204 No Content", "200 OK", "404 Not Found"];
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
        for call in [Call::Recovered, Call::Starting(412), Call::Ready(412), Call::Waiting] {
            proxy.send(call).await.unwrap();
        }
        assert!(proxy.send(Call::Ready(413)).await.unwrap_err().contains("404"));
        let asked = [
            "POST /v1/recovered HTTP/1.1",
            "POST /v1/snapshot/412/starting HTTP/1.1",
            "POST /v1/snapshot/412/ready HTTP/1.1",
            "GET /v1/waiting HTTP/1.1",
            "POST /v1/snapshot/413/ready HTTP/1.1",
        ];
        assert_eq!(server.await.unwrap(), asked);
        assert!(proxy.send(Call::Recovered).await.is_err(), "nobody is there any more");
        assert!(Http::new("127.0.0.1:7700").is_err() && Http::new("https://proxy").is_err());
    }
}
