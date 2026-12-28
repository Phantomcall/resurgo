//! Runs Lifeline, the thing under test, as its own program. Two things are taken from it: its record of the recovery,
//! and which snapshot it restored. Everything else Quorum finds out by itself.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use tokio::process::{Child, Command};
use tokio::time::timeout;

use crate::keep::Folder;
use crate::lab::Lab;
use crate::lab::command::signal;

pub struct Lifeline {
    child: Child,
    state: PathBuf,
}

/// All that Quorum needs of Lifeline's record.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Recovery {
    pub id: String,
    pub machine: String,
    /// The snapshot that it restored, or tries to.
    pub point: Option<String>,
    /// "running", "done" or "failed".
    pub result: String,
    /// The whole record, exactly as Lifeline saved it.
    #[serde(skip)]
    pub text: String,
}

impl Lifeline {
    /// `program` is `resurgo`, and `state` is a folder for its notes, which has to be a new one for each run. The
    /// settings and what Lifeline says go in the run's folder.
    pub fn start(lab: &Lab, program: &Path, state: &Path, strict: bool, folder: &Folder) -> Result<Self> {
        folder.write(Folder::LIFELINE, &settings(lab, state, strict)?)?;
        let log = folder.lines(Folder::LIFELINE_LOG)?;
        let mut command = Command::new(program);
        command.arg("--config").arg(folder.path(Folder::LIFELINE)).arg("run");
        lab.vx.let_in(&mut command);
        command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        // In a group of its own, Ctrl-C doesn't reach it. Quorum stops it when it is time.
        let child = command.process_group(0).kill_on_drop(true).spawn();
        let child = child.with_context(|| format!("cannot start {}", program.display()))?;
        Ok(Self { child, state: state.into() })
    }

    /// How it ended, if it did. It never should by itself.
    pub fn ended(&mut self) -> Result<Option<ExitStatus>> {
        self.child.try_wait().context("cannot tell whether Lifeline still runs")
    }

    /// Its newest recovery of this machine, finished or not.
    pub fn recovery(&self, machine: &str) -> Result<Option<Recovery>> {
        let dir = self.state.join("recoveries");
        if !dir.try_exists().with_context(|| format!("cannot read {}", dir.display()))? {
            return Ok(None);
        }
        let mut newest = None;
        for file in fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))? {
            let path = file?.path();
            // Its name has the time in milliseconds. Anything else is a file that Lifeline is still writing.
            let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            let time = name.strip_prefix("rec_").and_then(|name| name.strip_suffix(".json"));
            let Some(time) = time.and_then(|time| time.parse::<u64>().ok()) else { continue };
            let read = || {
                let text = fs::read_to_string(&path)?;
                let recovery: Recovery = serde_json::from_str(&text)?;
                anyhow::Ok(Recovery { text, ..recovery })
            };
            let recovery = read().with_context(|| format!("cannot read {}", path.display()))?;
            if recovery.machine == machine && newest.as_ref().is_none_or(|(newest, _)| time > *newest) {
                newest = Some((time, recovery));
            }
        }
        Ok(newest.map(|(_, recovery)| recovery))
    }

    /// Asks it to stop, and kills it if it hasn't after `limit`.
    pub async fn stop(mut self, limit: Duration) -> Result<()> {
        // `None` if it has ended already.
        let Some(process) = self.child.id() else { return Ok(()) };
        signal("TERM", &process.to_string()).await?;
        if timeout(limit, self.child.wait()).await.is_err() {
            self.child.kill().await.context("cannot stop Lifeline")?;
            bail!("Lifeline didn't stop in {} s, so it was killed", limit.as_secs_f32());
        }
        Ok(())
    }
}

/// `resurgo.toml` for this run, with the values that all our runs share.
fn settings(lab: &Lab, state: &Path, strict: bool) -> Result<String> {
    // A JSON string is a TOML string too.
    let text = |text: &str| serde_json::to_string(text);
    let state = std::path::absolute(state).context("the folder for Lifeline's notes has no path")?;
    let mut settings = format!(
        "snapshot_every = \"5s\"\nkeep_ready = 3\nconfirm_after = \"2s\"\n\
         # As in the cluster.toml that scripts/ writes.\ndead_after = \"15s\"\n\
         strict = {strict}\nstate_dir = {}\nstatus_listen = \"127.0.0.1:7600\"\n",
        text(&state.display().to_string())?
    );
    for worker in ["worker-0", "worker-1"] {
        settings += &format!("\n[power.{worker}]\n");
        for what in ["off", "on", "status"] {
            settings += &format!("{what} = {}\n", text(&lab.power.line(what, worker))?);
        }
    }
    Ok(settings)
}
