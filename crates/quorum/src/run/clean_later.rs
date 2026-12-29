//! `quorum clean`: cleans up after a run or a measurement whose Quorum was killed before it could, or tried and failed.

use anyhow::Result;

use super::cost::measurement::Measurement;
use super::plan::Plan;
use super::{Quorum, clean, leftover, say};
use crate::keep::Folder;

impl Quorum {
    /// Removes what the run left in the cluster, and makes its saved files fit to be published. Doing it twice is no
    /// harm.
    pub async fn clean(&self, run: &str) -> Result<()> {
        let folder = Folder::open(&self.root, run)?;
        // Things are removed by the run's name, so the folder has to be that run's own.
        if Measurement::of(&folder)?.is_none() {
            Plan::of(&folder)?;
        }
        leftover::stop(&self.lab, &folder, self.limits.stopping).await?;
        say(&format!("removing what run {run} made"));
        let cleaned = clean::up(&self.lab, run, &self.notes, &self.limits).await;
        // Also if something is left in the cluster. That can wait, and a key in a file can't.
        self.hide_key(&folder)?;
        // Without an outcome, it has to say why. If it broke off by itself, it has said so already.
        let has = |file| folder.path(file).exists();
        if ![Folder::SUMMARY, Folder::COST, Folder::BROKE_OFF].into_iter().any(has) {
            folder.write(Folder::BROKE_OFF, "Quorum ended before the run did\n")?;
        }
        cleaned?;
        say("done. Nothing of it is left in the cluster");
        Ok(())
    }
}
