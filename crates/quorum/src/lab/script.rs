//! One of our scripts that change a server, such as `scripts/power`. It says in one word how the server is afterwards.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::process::Command;

use super::command;

/// `power off` tries for about 5 seconds before it gives up, and `power on` takes about 1.
const LIMIT: Duration = Duration::from_secs(20);

/// Of a server's power, or of a pause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    On,
    Off,
    /// Never to be taken for off.
    Unknown,
}

#[derive(Clone, Debug)]
pub(super) struct Script {
    /// For messages.
    name: &'static str,
    file: PathBuf,
    cluster: PathBuf,
}

impl Script {
    pub(super) fn new(name: &'static str, file: &Path, cluster: &Path) -> Result<Self> {
        // Lifeline runs one of them in a folder that may not be ours.
        let file = file.canonicalize().with_context(|| format!("cannot find {}", file.display()))?;
        let cluster = cluster.canonicalize().with_context(|| format!("cannot find {}", cluster.display()))?;
        Ok(Self { name, file, cluster })
    }

    /// Does it, and is sure that it is done.
    pub(super) async fn make(&self, what: &str, server: &str) -> Result<()> {
        let said = self.ask(what, server).await?;
        if said != what {
            bail!("`{} {what} {server}` said {said:?}, not {what:?}", self.name);
        }
        Ok(())
    }

    pub(super) async fn status(&self, server: &str) -> Result<State> {
        Ok(match self.ask("status", server).await?.as_str() {
            "on" => State::On,
            "off" => State::Off,
            _ => State::Unknown,
        })
    }

    /// What it says.
    pub(super) async fn ask(&self, what: &str, server: &str) -> Result<String> {
        let mut command = Command::new(&self.file);
        command.args([what, server]).env("CLUSTER_DIR", &self.cluster);
        command::good(&format!("{} {what} {server}", self.name), command, "", LIMIT).await
    }

    /// The same as a line for a shell.
    pub(super) fn line(&self, what: &str, server: &str) -> String {
        let quoted = |path: &Path| format!("'{}'", path.display().to_string().replace('\'', r"'\''"));
        format!("CLUSTER_DIR={} {} {what} {server}", quoted(&self.cluster), quoted(&self.file))
    }
}
