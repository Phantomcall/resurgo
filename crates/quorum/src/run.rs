//! Makes one run, from a healthy cluster to a verdict.
//!
//! The order is always the same: look whether the cluster is [`ready`], [`carry_out`] the plan, [`clean`] up, and judge
//! what was saved. However the plan goes, what it made is removed again.

mod carry_out;
pub mod clean;
mod clean_later;
mod direct;
pub mod fault;
mod leftover;
pub mod limits;
pub mod plan;
mod ready;
mod recovery;
pub mod replay;
mod say;
mod service;
pub mod tested;
mod wait;
mod worker;

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};

use crate::judge::Judgement;
use crate::keep::{Folder, conclude};
use crate::lab::Lab;
use limits::Limits;
use plan::Plan;
pub use say::say;

/// Everything that a run needs, besides its plan.
pub struct Quorum {
    pub lab: Lab,
    /// The repository's folder. The run is saved in its `results/`.
    pub root: PathBuf,
    /// The program under test.
    pub lifeline: PathBuf,
    /// Where each run gets a folder for Lifeline's own notes.
    pub notes: PathBuf,
    pub limits: Limits,
}

impl Quorum {
    /// Carries out the plan and judges it. When `stop` is done, the run breaks off.
    ///
    /// An error means that there is no verdict: something of ours failed, and not Resurgo. When Resurgo fails, that is a
    /// verdict.
    pub async fn run(&self, plan: &Plan, stop: impl Future<Output = ()>) -> Result<Judgement> {
        ready::check(&self.lab, plan, &self.limits).await?;
        let folder = Folder::create(&self.root, &plan.run)?;
        folder.write_json(Folder::PLAN, plan)?;
        let went = tokio::select! {
            went = self.carry_out(plan, &folder) => went,
            // Dropping the other branch stops Lifeline, the clients and the probe.
            () = stop => Err(anyhow!("it was stopped by hand")),
        };
        say("removing what this run made");
        if let Err(error) = clean::up(&self.lab, plan, &self.notes, &self.limits).await {
            say(&format!("not everything could be removed: {error:#}. Try again with: quorum clean {}", plan.run));
        }
        self.hide_key(&folder)?;
        if let Err(error) = &went {
            folder.write(Folder::BROKE_OFF, &format!("{error:#}\n"))?;
        }
        went.with_context(|| format!("run {} broke off, so it has no verdict", plan.run))?;
        conclude(&folder)
    }

    /// Takes the cluster's key out of the run's files, because they are published.
    fn hide_key(&self, folder: &Folder) -> Result<()> {
        for file in folder.change_all(|text| self.lab.vx.without_key(text))? {
            say(&format!("the cluster's key was in {file}. It is taken out"));
        }
        Ok(())
    }
}
