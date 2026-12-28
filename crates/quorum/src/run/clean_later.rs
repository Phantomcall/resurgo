//! `quorum clean`: cleans up after a run whose Quorum was killed before it could.

use anyhow::{Context, Result};

use super::{Quorum, clean, leftover, say};
use crate::keep::Folder;

impl Quorum {
    /// Removes what the run left in the cluster, and makes its saved files fit to be published. Doing it twice is no
    /// harm.
    pub async fn clean(&self, run: &str) -> Result<()> {
        let folder = Folder::open(&self.root, run)?;
        let plan = folder.read(Folder::PLAN)?.context("the run has no plan, so it made nothing")?;
        let plan = serde_json::from_str(&plan).context("the run's plan can't be read")?;
        leftover::stop(&self.lab, &folder, self.limits.stopping).await?;
        say(&format!("removing what run {run} made"));
        let cleaned = clean::up(&self.lab, &plan, &self.notes, &self.limits).await;
        // Also if something is left in the cluster. That can wait, and a key in a file can't.
        self.hide_key(&folder)?;
        cleaned?;
        say("done. Nothing of it is left in the cluster");
        Ok(())
    }
}
