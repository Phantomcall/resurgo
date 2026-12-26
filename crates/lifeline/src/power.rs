//! Turning a worker off and proving that it is off.

use std::collections::BTreeMap;
use std::future::Future;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use crate::config::PowerCommands;

const COMMAND_LIMIT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerState {
    On,
    Off,
    /// Treated as still on.
    Unknown,
}

pub trait Power: Send + Sync + 'static {
    /// Asks for the worker to be powered off. Success is not proof: only [`Power::status`] is.
    fn off(&self, worker: &str) -> impl Future<Output = Result<(), String>> + Send;
    fn status(&self, worker: &str) -> impl Future<Output = PowerState> + Send;
}

/// Runs the commands in `resurgo.toml`.
pub struct Commands(pub BTreeMap<String, PowerCommands>);

impl Commands {
    async fn run(command: &str) -> Result<String, String> {
        let child = Command::new("sh").arg("-c").arg(command).stdin(Stdio::null()).kill_on_drop(true).output();
        let done = tokio::time::timeout(COMMAND_LIMIT, child)
            .await
            .map_err(|_| format!("`{command}` did not finish in {} s", COMMAND_LIMIT.as_secs()))?
            .map_err(|error| format!("`{command}` could not start: {error}"))?;
        if !done.status.success() {
            let said = String::from_utf8_lossy(&done.stderr);
            return Err(format!("`{command}` failed ({}): {}", done.status, said.trim()));
        }
        Ok(String::from_utf8_lossy(&done.stdout).trim().to_owned())
    }
}

impl Power for Commands {
    async fn off(&self, worker: &str) -> Result<(), String> {
        let commands = self.0.get(worker).ok_or_else(|| format!("resurgo.toml has no [power.{worker}]"))?;
        Self::run(&commands.off).await.map(drop)
    }

    async fn status(&self, worker: &str) -> PowerState {
        let Some(commands) = self.0.get(worker) else { return PowerState::Unknown };
        match Self::run(&commands.status).await.as_deref() {
            Ok("off") => PowerState::Off,
            Ok("on") => PowerState::On,
            Ok(other) => {
                tracing::warn!(worker, answer = other, "power status is neither on nor off");
                PowerState::Unknown
            }
            Err(error) => {
                tracing::warn!(worker, error, "cannot read the power status");
                PowerState::Unknown
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(status: &str) -> Commands {
        let one = PowerCommands { off: "exit 3".into(), on: "true".into(), status: status.into() };
        Commands(BTreeMap::from([("w".to_owned(), one)]))
    }

    #[tokio::test]
    async fn only_a_clean_off_counts_as_off() {
        assert_eq!(commands("echo off").status("w").await, PowerState::Off);
        assert_eq!(commands("echo on").status("w").await, PowerState::On);
        assert_eq!(commands("echo offline").status("w").await, PowerState::Unknown);
        assert_eq!(commands("echo off; exit 1").status("w").await, PowerState::Unknown);
        assert_eq!(commands("echo off").status("other").await, PowerState::Unknown);
    }

    #[tokio::test]
    async fn a_failing_command_is_reported() {
        assert!(commands("").off("w").await.unwrap_err().contains("failed"));
        assert!(commands("").off("other").await.unwrap_err().contains("[power.other]"));
    }
}
