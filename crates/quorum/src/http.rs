//! Asks the demo service through its public address.

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use http_body_util::{BodyExt, Empty};
use hyper::body::Bytes;
use hyper::{StatusCode, Uri};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;

#[derive(Clone)]
pub struct Http(Client<HttpConnector, Empty<Bytes>>);

impl Http {
    /// Every request makes a connection of its own, as a new visitor would. One that is left from before a recovery
    /// leads to the dead copy, and would hide that the new one answers.
    pub fn new() -> Self {
        Self(Client::builder(TokioExecutor::new()).pool_max_idle_per_host(0).build_http())
    }

    /// The body of a good answer. The limit is for the whole answer, not only for its start.
    pub async fn get(&self, uri: &Uri, limit: Duration) -> Result<String> {
        let ask = async {
            let answer = self.0.get(uri.clone()).await?;
            let status = answer.status();
            ensure!(status == StatusCode::OK, "it answered {status}");
            let body = answer.into_body().collect().await?.to_bytes();
            Ok(String::from_utf8(body.into())?)
        };
        let answer = tokio::time::timeout(limit, ask).await;
        answer.map_err(anyhow::Error::from).flatten().with_context(|| format!("no good answer from {uri}"))
    }
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}
