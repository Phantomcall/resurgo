//! Brings the worker back whose power was cut.

use std::time::Duration;

use anyhow::Result;

use super::wait::until;
use crate::lab::Lab;

/// Turns it on, if it isn't, and waits until virtax calls it healthy.
pub async fn bring_back(lab: &Lab, worker: &str, limit: Duration) -> Result<()> {
    lab.power.on(worker).await?;
    until(&format!("{worker} to be healthy again"), limit, async || {
        let workers = lab.vx.workers().await?;
        Ok(workers.iter().any(|one| one.name == worker && one.health == "alive").then_some(()))
    })
    .await
}
