//! What Quorum has to know about the host itself, before it starts a run.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::process::Command;

use super::command;

#[derive(Debug)]
pub struct Host {
    /// Where the kernel lists what runs: `/proc`.
    processes: PathBuf,
    cluster: PathBuf,
}

impl Host {
    pub fn new(processes: &Path, cluster: &Path) -> Self {
        Self { processes: processes.into(), cluster: cluster.into() }
    }

    /// The command lines of every other Lifeline and Quorum that is running. A second Lifeline would work on the same
    /// machine, and a second Quorum would cut the power under this one's run.
    pub fn others(&self) -> Result<Vec<String>> {
        let list = fs::read_dir(&self.processes);
        let list = list.with_context(|| format!("cannot read {}", self.processes.display()))?;
        let mut others = Vec::new();
        for entry in list {
            let entry = entry?;
            // Only a process has a number for a name. `self` and `thread-self` are the one that asks, listed again.
            let number = entry.file_name().to_str().and_then(|name| name.parse::<u32>().ok());
            if number.is_none_or(|number| number == std::process::id()) {
                continue;
            }
            // A process can end while we look.
            let Ok(line) = fs::read_to_string(entry.path().join("cmdline")) else { continue };
            let words: Vec<_> = line.split_terminator('\0').collect();
            let program = words.first().and_then(|first| Path::new(first).file_name()?.to_str());
            if matches!(program, Some("resurgo" | "quorum")) && words.contains(&"run") {
                others.push(words.join(" "));
            }
        }
        Ok(others)
    }

    /// The free space on the disk that has the cluster's own disks.
    pub async fn free_bytes(&self) -> Result<u64> {
        let mut command = Command::new("df");
        command.args(["--output=avail", "-B1"]).arg(&self.cluster);
        let said = command::good("df", command, "", Duration::from_secs(10)).await?;
        let last = said.lines().last().unwrap_or_default().trim();
        last.parse().with_context(|| format!("`df` said {said:?}"))
    }
}
