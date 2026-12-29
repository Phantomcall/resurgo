//! What Quorum has to know about the host itself, before it starts a run.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::process::Command;

use super::command;

/// What Lifeline and Quorum are told to do when they work on the cluster. `quorum clean` looks for them itself.
const WORKING: [&str; 4] = ["run", "replay", "demo", "cost"];

#[derive(Debug)]
pub struct Host {
    /// Where the kernel lists what runs: `/proc`.
    processes: PathBuf,
    cluster: PathBuf,
}

/// Another Lifeline, strict proxy or Quorum that is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Other {
    pub process: u32,
    /// Its command line.
    words: Vec<String>,
    /// The folder of the run that it is the strict proxy of.
    proxy_of: Option<PathBuf>,
}

impl Other {
    /// Whether it is the Lifeline that was started with this settings file. Each run has its own.
    pub fn has_settings(&self, file: &Path) -> bool {
        self.words.windows(2).any(|two| two[0] == "--config" && Path::new(&two[1]) == file)
    }

    /// What to do about it, if it is in the way.
    pub fn next(&self) -> String {
        let of_run = |file: &Path| Some(file.file_name()?.to_str()?.to_owned()).filter(|name| name.starts_with("r-"));
        let settings = self.words.windows(2).find(|two| two[0] == "--config").map(|two| Path::new(&two[1]));
        // Each run's settings are in its folder, and so is its proxy.
        match settings.and_then(Path::parent).or(self.proxy_of.as_deref()).and_then(of_run) {
            Some(run) => format!("target/release/quorum clean {run}"),
            None => format!("wait until it is done, or stop it with: kill {}", self.process),
        }
    }

    /// Whether it is the strict proxy that was started for the run with this folder.
    pub fn is_proxy_of(&self, run: &Path) -> bool {
        self.proxy_of.as_deref() == Some(run)
    }
}

impl fmt::Display for Other {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words.join(" "))
    }
}

impl Host {
    pub fn new(processes: &Path, cluster: &Path) -> Self {
        Self { processes: processes.into(), cluster: cluster.into() }
    }

    /// Every other Lifeline, strict proxy and Quorum that is running. A second Lifeline would work on the same machine, and
    /// a second Quorum would cut the power under this one's run.
    pub fn others(&self) -> Result<Vec<Other>> {
        let list = fs::read_dir(&self.processes);
        let list = list.with_context(|| format!("cannot read {}", self.processes.display()))?;
        let mut others = Vec::new();
        for entry in list {
            let entry = entry?;
            // Only a process has a number for a name. `self` and `thread-self` are the one that asks, listed again.
            let process = entry.file_name().to_str().and_then(|name| name.parse().ok());
            let Some(process) = process.filter(|process| *process != std::process::id()) else { continue };
            // A process can end while we look.
            let Ok(line) = fs::read_to_string(entry.path().join("cmdline")) else { continue };
            let words: Vec<_> = line.split_terminator('\0').map(str::to_owned).collect();
            let program = words.first().and_then(|first| Path::new(first).file_name()?.to_str());
            let is_proxy = program == Some("resurgo-proxy");
            let works = || words.iter().any(|word| WORKING.contains(&word.as_str()));
            if is_proxy || matches!(program, Some("resurgo" | "quorum")) && works() {
                // Quorum starts it in the run's folder.
                let proxy_of = fs::read_link(entry.path().join("cwd")).ok().filter(|_| is_proxy);
                others.push(Other { process, words, proxy_of });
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
