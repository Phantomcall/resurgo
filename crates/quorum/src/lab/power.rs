//! Cuts a worker's power and turns it on again, with `scripts/power`.

use std::path::Path;

use anyhow::{Result, ensure};

use super::script::{Script, State};

#[derive(Clone, Debug)]
pub struct Power(Script);

impl Power {
    pub fn new(script: &Path, cluster: &Path) -> Result<Self> {
        Ok(Self(Script::new("power", script, cluster)?))
    }

    /// Kills the worker at once, like pulling its plug. When this is done, it is certainly off.
    pub async fn off(&self, worker: &str) -> Result<()> {
        // Without ctl-0 there is no virtax, and its disk is the storage of the whole cluster.
        ensure!(worker.starts_with("worker-"), "Quorum only cuts the power of workers, not of {worker}");
        self.0.make("off", worker).await
    }

    pub async fn on(&self, worker: &str) -> Result<()> {
        self.0.make("on", worker).await
    }

    pub async fn status(&self, server: &str) -> Result<State> {
        self.0.status(server).await
    }

    /// The same as a line for a shell. Lifeline's settings need it like that.
    pub fn line(&self, what: &str, worker: &str) -> String {
        self.0.line(what, worker)
    }
}
