//! Asks the service again and again whether it is there, and whether it still has its memory.

use std::fs::File;
use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result};
use hyper::Uri;
use serde::Deserialize;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::MissedTickBehavior;

use super::Stop;
use crate::evidence::Probe;
use crate::http::Http;
use crate::time::now_ns;

const EVERY: Duration = Duration::from_millis(200);
/// How long a request waits for its answer.
const LIMIT: Duration = Duration::from_secs(1);

/// The next request doesn't wait for the last one. So the time of the first good answer is known to 200 ms, even when
/// the ones before it get no answer at all.
pub(super) async fn ask(memory: Uri, out: File, mut stop: Stop) -> Result<u64> {
    let http = Http::new();
    let (asked, answers) = mpsc::unbounded_channel();
    let kept = tokio::spawn(keep(answers, out));
    let mut every = tokio::time::interval(EVERY);
    every.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            () = stop.asked() => break,
            _ = every.tick() => {}
        }
        if asked.send(tokio::spawn(one(http.clone(), memory.clone()))).is_err() {
            // It can't be kept any more. The reason is below.
            break;
        }
    }
    drop(asked);
    kept.await.context("it crashed")?
}

async fn one(http: Http, memory: Uri) -> Probe {
    #[derive(Deserialize)]
    struct Memory {
        started_at: String,
    }
    let start_ns = now_ns();
    let answer = http.get(&memory, LIMIT).await;
    let end_ns = now_ns();
    let memory = answer.ok().and_then(|body| serde_json::from_str::<Memory>(&body).ok());
    Probe { start_ns, end_ns, started_at: memory.map(|memory| memory.started_at) }
}

/// Writes one line for each request, in the order they were sent, and counts them.
async fn keep(mut answers: mpsc::UnboundedReceiver<JoinHandle<Probe>>, mut out: File) -> Result<u64> {
    let mut kept = 0;
    while let Some(answer) = answers.recv().await {
        let line = serde_json::to_string(&answer.await.context("a request crashed")?)?;
        out.write_all(format!("{line}\n").as_bytes()).context("cannot save what the probe saw")?;
        kept += 1;
    }
    Ok(kept)
}
