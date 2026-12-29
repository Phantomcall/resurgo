//! Undoes the fault, whatever it was.

use std::time::Duration;

use anyhow::Result;

use super::wait::until;
use crate::lab::Lab;

/// Turns the worker on, connects it and lets virtax's program go on, where that is needed. Then waits until virtax calls
/// it healthy.
pub async fn bring_back(lab: &Lab, worker: &str, limit: Duration) -> Result<()> {
    lab.power.on(worker).await?;
    // Only now, because after a restart of the host there is no link before the worker is on.
    lab.link.connect(worker).await?;
    // Over SSH, which a worker only answers some seconds after it was turned on.
    let what = format!("virtax's program on {worker} to go on");
    until(&what, limit, async || lab.pause.end(worker).await.map(Some)).await?;
    until(&format!("{worker} to be healthy again"), limit, async || {
        let workers = lab.vx.workers().await?;
        Ok(workers.iter().any(|one| one.name == worker && one.health == "alive").then_some(()))
    })
    .await
}
