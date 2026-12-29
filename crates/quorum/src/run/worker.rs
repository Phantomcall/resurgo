//! Undoes the fault, whatever it was.

use std::time::Duration;

use anyhow::Result;

use super::wait::until;
use crate::lab::Lab;

/// Turns the worker on and connects it, where that is needed, and waits until virtax calls it healthy.
pub async fn bring_back(lab: &Lab, worker: &str, limit: Duration) -> Result<()> {
    lab.power.on(worker).await?;
    // Only now, because after a restart of the host there is no link before the worker is on.
    lab.link.connect(worker).await?;
    until(&format!("{worker} to be healthy again"), limit, async || {
        let workers = lab.vx.workers().await?;
        Ok(workers.iter().any(|one| one.name == worker && one.health == "alive").then_some(()))
    })
    .await
}
