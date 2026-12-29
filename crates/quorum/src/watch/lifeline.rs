//! Runs Lifeline, the thing under test, as its own program. Two things are taken from it: its record of the recovery,
//! and which snapshot it restored. Everything else Quorum finds out by itself.

use std::fs::{self, File};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;
use tokio::process::Command;

use super::program::Program;
use crate::keep::Folder;
use crate::lab::{Lab, WORKERS};

pub struct Lifeline {
    program: Program,
    /// How to start it again.
    file: PathBuf,
    settings: PathBuf,
    log: File,
    log_path: PathBuf,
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
    /// What it has begun so far, the newest last.
    #[serde(default)]
    pub steps: Vec<Step>,
    /// The whole record, exactly as Lifeline saved it.
    #[serde(skip)]
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Step {
    /// Such as "restoring".
    pub step: String,
}

impl Recovery {
    pub fn has_begun(&self, step: &str) -> bool {
        self.steps.iter().any(|one| one.step == step)
    }
}

impl Lifeline {
    /// `program` is `resurgo`, and `state` is a folder for its notes, which has to be a new one for each run. With the
    /// address of a strict proxy, it runs in strict mode. The settings and what Lifeline says go in the run's folder.
    pub fn start(lab: &Lab, program: &Path, state: &Path, proxy: Option<SocketAddr>, folder: &Folder) -> Result<Self> {
        folder.write(Folder::LIFELINE, &settings(lab, state, proxy)?)?;
        let (settings, log) = (folder.path(Folder::LIFELINE), folder.lines(Folder::LIFELINE_LOG)?);
        let running = begin(lab, program, &settings, &log)?;
        let log_path = folder.path(Folder::LIFELINE_LOG);
        Ok(Self { program: running, file: program.into(), settings, log, log_path, state: state.into() })
    }

    /// As if it had crashed: it can't finish anything. It is gone when this is done. An error if it was before.
    pub async fn kill(&mut self) -> Result<()> {
        self.program.kill().await
    }

    /// After [`Self::kill`]: with the same settings and notes, and it goes on in the same log.
    pub fn start_again(&mut self, lab: &Lab) -> Result<()> {
        self.program = begin(lab, &self.file, &self.settings, &self.log)?;
        Ok(())
    }

    /// All that it has said so far. The last line may not be complete yet.
    pub fn log(&self) -> Result<String> {
        let log = fs::read(&self.log_path).with_context(|| format!("cannot read {}", self.log_path.display()))?;
        Ok(String::from_utf8_lossy(&log).into_owned())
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

    /// An error says what was wrong with it, such as that it had ended by itself.
    pub async fn stop(self, limit: Duration) -> Result<()> {
        self.program.stop(limit).await
    }
}

fn begin(lab: &Lab, program: &Path, settings: &Path, log: &File) -> Result<Program> {
    let mut command = Command::new(program);
    command.arg("--config").arg(settings).arg("run");
    lab.vx.let_in(&mut command);
    Program::start("Lifeline", command, log.try_clone()?)
}

/// `resurgo.toml` for this run, with the values that all our runs share.
fn settings(lab: &Lab, state: &Path, proxy: Option<SocketAddr>) -> Result<String> {
    // A JSON string is a TOML string too.
    let text = |text: &str| serde_json::to_string(text);
    let state = std::path::absolute(state).context("the folder for Lifeline's notes has no path")?;
    let mut settings = format!(
        "snapshot_every = \"5s\"\nkeep_ready = 3\nconfirm_after = \"2s\"\n\
         # As in the cluster.toml that scripts/ writes.\ndead_after = \"15s\"\n\
         strict = {}\nstate_dir = {}\nstatus_listen = \"127.0.0.1:7600\"\n",
        proxy.is_some(),
        text(&state.display().to_string())?
    );
    if let Some(proxy) = proxy {
        settings += &format!("proxy = \"http://{proxy}\"\n");
    }
    for worker in WORKERS {
        settings += &format!("\n[power.{worker}]\n");
        for what in ["off", "on", "status"] {
            settings += &format!("{what} = {}\n", text(&lab.power.line(what, worker))?);
        }
    }
    Ok(settings)
}
