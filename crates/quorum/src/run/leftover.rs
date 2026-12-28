//! Stops the Lifeline of a run whose Quorum was killed. It works on without Quorum, and would go on taking snapshots of a
//! machine that is about to be removed.

use std::time::Duration;

use anyhow::{Result, bail, ensure};

use super::say;
use super::wait::until;
use crate::keep::Folder;
use crate::lab::command::signal;
use crate::lab::{Lab, Other};

/// Stops nothing if anything else is running: then the run may still be going on, or somebody works on the cluster.
pub async fn stop(lab: &Lab, folder: &Folder, limit: Duration) -> Result<()> {
    let settings = folder.path(Folder::LIFELINE);
    let (left, others): (Vec<_>, Vec<_>) = lab.host.others()?.into_iter().partition(|one| one.has_settings(&settings));
    let others: Vec<_> = others.iter().map(ToString::to_string).collect();
    ensure!(others.is_empty(), "this is still running, and has to end first:\n- {}", others.join("\n- "));
    for lifeline in left {
        say("stopping the Lifeline that this run left behind");
        end(lab, &lifeline, limit).await?;
    }
    Ok(())
}

/// Asks it to stop, and kills it if it hasn't after `limit`.
async fn end(lab: &Lab, lifeline: &Other, limit: Duration) -> Result<()> {
    for how in ["TERM", "KILL"] {
        // This fails if it ended by itself just now. Whether it is gone is what counts.
        let _ = signal(how, &lifeline.process.to_string()).await;
        let gone = async || Ok((!lab.host.others()?.contains(lifeline)).then_some(()));
        if until("Lifeline to stop", limit, gone).await.is_ok() {
            return Ok(());
        }
    }
    bail!("cannot stop process {}: {lifeline}", lifeline.process)
}
