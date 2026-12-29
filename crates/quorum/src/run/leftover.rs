//! Stops the Lifeline and the strict proxy of a run whose Quorum was killed. They work on without Quorum. Lifeline would
//! go on taking snapshots of a machine that is about to be removed, and the next strict proxy could not listen.

use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};

use super::say;
use super::wait::until;
use crate::keep::Folder;
use crate::lab::command::signal;
use crate::lab::{Lab, Other};

/// Stops nothing if anything else is running: then the run may still be going on, or somebody works on the cluster.
pub async fn stop(lab: &Lab, folder: &Folder, limit: Duration) -> Result<()> {
    let (settings, run) = (folder.path(Folder::LIFELINE), folder.path(""));
    // As the kernel says it.
    let run = run.canonicalize().with_context(|| format!("cannot find {}", run.display()))?;
    let ours = |one: &Other| one.has_settings(&settings) || one.is_proxy_of(&run);
    let (left, others): (Vec<_>, Vec<_>) = lab.host.others()?.into_iter().partition(ours);
    let others: Vec<_> = others.iter().map(|other| format!("- {other}\n  Next: {}", other.next())).collect();
    ensure!(others.is_empty(), "this is still running, and has to end first:\n{}", others.join("\n"));
    for program in left {
        say(&format!("stopping what this run left behind: {program}"));
        end(lab, &program, limit).await?;
    }
    Ok(())
}

/// Asks it to stop, and kills it if it hasn't after `limit`.
async fn end(lab: &Lab, program: &Other, limit: Duration) -> Result<()> {
    for how in ["TERM", "KILL"] {
        // This fails if it ended by itself just now. Whether it is gone is what counts.
        let _ = signal(how, &program.process.to_string()).await;
        let gone = async || Ok((!lab.host.others()?.contains(program)).then_some(()));
        if until("it to stop", limit, gone).await.is_ok() {
            return Ok(());
        }
    }
    bail!("cannot stop process {0}: {program}\nNext: sudo kill -9 {0}, and then the same again", program.process)
}
