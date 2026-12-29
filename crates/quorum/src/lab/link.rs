//! Cuts a worker off from the network and connects it again, with `scripts/link`.

use std::path::Path;

use anyhow::{Result, ensure};

use super::script::Script;

#[derive(Clone, Debug)]
pub struct Link(Script);

impl Link {
    pub fn new(script: &Path, cluster: &Path) -> Result<Self> {
        Ok(Self(Script::new("link", script, cluster)?))
    }

    /// Like pulling its cable. The worker runs on, and so do its machines.
    pub async fn cut(&self, worker: &str) -> Result<()> {
        // Without ctl-0 there is no virtax.
        ensure!(worker.starts_with("worker-"), "Quorum only cuts workers off from the network, not {worker}");
        self.0.make("down", worker).await
    }

    /// Turning a worker on doesn't do this.
    pub async fn connect(&self, worker: &str) -> Result<()> {
        self.0.make("up", worker).await
    }

    /// Only if that is certain.
    pub async fn is_connected(&self, worker: &str) -> Result<bool> {
        Ok(self.0.ask("status", worker).await? == "up")
    }
}
