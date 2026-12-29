//! Freezes virtax's worker program and lets it go on, with `scripts/pause`.

use std::path::Path;

use anyhow::Result;

use super::script::Script;

#[derive(Clone, Debug)]
pub struct Pause(Script);

impl Pause {
    pub fn new(script: &Path, cluster: &Path) -> Result<Self> {
        Ok(Self(Script::new("pause", script, cluster)?))
    }

    /// Virtax calls the worker dead after a while. But its machines run on, and people still reach them.
    pub async fn begin(&self, worker: &str) -> Result<()> {
        self.0.make("on", worker).await
    }

    /// Does nothing if the program isn't frozen. The worker has to run, and to have started.
    pub async fn end(&self, worker: &str) -> Result<()> {
        self.0.make("off", worker).await
    }

    /// Whether the program runs and isn't frozen. Only if that is certain.
    pub async fn is_over(&self, worker: &str) -> Result<bool> {
        Ok(self.0.ask("status", worker).await? == "off")
    }
}
