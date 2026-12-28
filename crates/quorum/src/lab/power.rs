//! Cuts a worker's power and turns it on again, with `scripts/power`.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tokio::process::Command;

use super::command;

/// `off` tries for about 5 seconds before it gives up, and `on` takes about 1.
const LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub struct Power {
    script: PathBuf,
    cluster: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// Never to be taken for off.
    Unknown,
}

impl Power {
    pub fn new(script: &Path, cluster: &Path) -> Result<Self> {
        // Lifeline runs the script in a folder that may not be ours.
        let script = script.canonicalize().with_context(|| format!("cannot find {}", script.display()))?;
        let cluster = cluster.canonicalize().with_context(|| format!("cannot find {}", cluster.display()))?;
        Ok(Self { script, cluster })
    }

    /// Kills the worker at once, like pulling its plug. When this is done, it is certainly off.
    pub async fn off(&self, worker: &str) -> Result<()> {
        // Without ctl-0 there is no virtax, and its disk is the storage of the whole cluster.
        ensure!(worker.starts_with("worker-"), "Quorum only cuts the power of workers, not of {worker}");
        self.expect("off", worker).await
    }

    pub async fn on(&self, worker: &str) -> Result<()> {
        self.expect("on", worker).await
    }

    pub async fn status(&self, server: &str) -> Result<State> {
        Ok(match self.run("status", server).await?.as_str() {
            "on" => State::On,
            "off" => State::Off,
            _ => State::Unknown,
        })
    }

    /// The same as a line for a shell. Lifeline's settings need it like that.
    pub fn line(&self, what: &str, worker: &str) -> String {
        let quoted = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', r"'\''"));
        format!("CLUSTER_DIR={} {} {what} {worker}", quoted(&self.cluster), quoted(&self.script))
    }

    async fn expect(&self, what: &str, worker: &str) -> Result<()> {
        let said = self.run(what, worker).await?;
        if said != what {
            bail!("`power {what} {worker}` said {said:?}, not {what:?}");
        }
        Ok(())
    }

    async fn run(&self, what: &str, server: &str) -> Result<String> {
        let mut command = Command::new(&self.script);
        command.args([what, server]).env("CLUSTER_DIR", &self.cluster);
        command::good(&format!("power {what} {server}"), command, "", LIMIT).await
    }
}
