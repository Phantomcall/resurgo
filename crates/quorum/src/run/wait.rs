//! Waits for something to become true, but never forever.

use std::time::Duration;

use anyhow::{Result, bail};
use tokio::time::{Instant, sleep};

const EVERY: Duration = Duration::from_millis(250);

/// Looks again and again, until there is something or the time is up. An error is no reason to stop: a server that is
/// starting refuses for a while. The last one is told if the time runs out.
pub async fn until<T>(what: &str, limit: Duration, mut look: impl AsyncFnMut() -> Result<Option<T>>) -> Result<T> {
    let end = Instant::now() + limit;
    loop {
        let last = match look().await {
            Ok(Some(found)) => return Ok(found),
            Ok(None) => None,
            Err(error) => Some(error),
        };
        if Instant::now() >= end {
            let limit = limit.as_secs_f32();
            match last {
                Some(error) => return Err(error.context(format!("waited {limit} s for {what}"))),
                None => bail!("waited {limit} s for {what}"),
            }
        }
        sleep(EVERY).await;
    }
}
