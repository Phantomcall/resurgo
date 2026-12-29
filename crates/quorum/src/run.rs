//! Makes one run, from a healthy cluster to a verdict.
//!
//! The order is always the same: look whether the cluster is [`ready`], [`carry_out`] the plan, [`clean`] up, and judge
//! what was saved. However the plan goes, what it made is removed again.

mod carry_out;
pub mod clean;
mod clean_later;
pub mod complain;
mod copies;
pub mod cost;
mod direct;
mod earlier;
pub mod ended;
mod fault;
mod fit;
pub mod harder;
mod leftover;
pub mod limits;
pub mod name;
pub mod plan;
mod ready;
mod recovery;
pub mod replay;
pub(crate) mod say;
mod second;
mod service;
pub mod shown;
pub mod tested;
pub(crate) mod wait;
mod worker;

use std::path::PathBuf;

use anyhow::{Context, Result, anyhow};

use crate::judge::Judgement;
use crate::keep::{Folder, conclude};
use crate::lab::Lab;
use crate::watch::ProxyPlace;
use ended::Ended;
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
    /// In strict mode, this one is tested too.
    pub proxy: ProxyPlace,
    /// Where each run gets a folder for Lifeline's own notes.
    pub notes: PathBuf,
    pub limits: Limits,
    /// Shows each second what happens, in four parts, for `quorum demo`. The run itself is the same.
    pub live: bool,
}

impl Quorum {
    /// Carries out the plan and judges it. When `stop` is done, the run breaks off.
    ///
    /// An error means that the run didn't begin, and that nothing in the cluster was touched.
    pub async fn run(&self, plan: &Plan, stop: impl Future<Output = ()>) -> Result<Ended> {
        ready::check(self, plan).await?;
        let folder = match plan.second {
            None => Folder::create(&self.root, &plan.run)?,
            Some(_) => Folder::create_harder(&self.root, &plan.run)?,
        };
        folder.write_json(Folder::PLAN, plan)?;
        let went = tokio::select! {
            went = self.carry_out(plan, &folder) => went,
            // Dropping the other branch stops Lifeline, the clients and the probe.
            () = stop => Err(anyhow!("it was stopped by hand")),
        };
        let left = self.clean_up(&plan.run).await;
        Ok(Ended { verdict: self.verdict(&folder, went), left })
    }

    /// Removes what the run made in the cluster. If that fails, this says what went wrong, and what to do about it.
    async fn clean_up(&self, run: &str) -> Option<String> {
        say("removing what this run made");
        let error = clean::up(&self.lab, run, &self.notes, &self.limits).await.err()?;
        Some(format!("cleaning up after run {run} failed: {error:#}\nNext: target/release/quorum clean {run}"))
    }

    /// Makes the saved files fit to be published, and judges the run if it `went` to its end.
    fn verdict(&self, folder: &Folder, went: Result<()>) -> Result<Judgement> {
        self.hide_key(folder)?;
        if let Err(error) = &went {
            folder.write(Folder::BROKE_OFF, &format!("{error:#}\n"))?;
        }
        went.with_context(|| format!("run {} broke off, so it has no verdict", folder.run()))?;
        conclude(folder)
    }

    /// Takes the cluster's key out of the run's files, because they are published.
    fn hide_key(&self, folder: &Folder) -> Result<()> {
        for file in folder.change_all(|text| self.lab.vx.without_key(text))? {
            say(&format!("the cluster's key was in {file}. It is taken out"));
        }
        Ok(())
    }
}
