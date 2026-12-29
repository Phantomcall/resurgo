//! A program of Resurgo's that Quorum starts for one run, and stops at its end.

use std::fs::File;
use std::process::{ExitStatus, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::process::{Child, Command};
use tokio::time::timeout;

use crate::lab::command::signal;

pub(super) struct Program {
    /// For messages.
    name: &'static str,
    child: Child,
}

impl Program {
    /// What it says goes in `log`.
    pub(super) fn start(name: &'static str, mut command: Command, log: File) -> Result<Self> {
        command.stdin(Stdio::null()).stdout(log.try_clone()?).stderr(log);
        // In a group of its own, Ctrl-C doesn't reach it. Quorum stops it when it is time.
        command.process_group(0).kill_on_drop(true);
        let child = command.spawn();
        let child = child.with_context(|| format!("cannot start {}", command.as_std().get_program().display()))?;
        Ok(Self { name, child })
    }

    /// How it ended, if it did.
    pub(super) fn ended(&mut self) -> Result<Option<ExitStatus>> {
        self.child.try_wait().with_context(|| format!("cannot tell whether {} still runs", self.name))
    }

    /// Goes on as long as the program, and then gives the error for that. It never should end by itself.
    pub(super) async fn breaks_off(&mut self) -> anyhow::Error {
        match self.child.wait().await {
            Ok(status) => self.ended_by_itself(status),
            Err(error) => anyhow::Error::from(error).context(format!("cannot tell whether {} still runs", self.name)),
        }
    }

    fn ended_by_itself(&self, status: ExitStatus) -> anyhow::Error {
        anyhow::anyhow!("{} ended by itself ({status})", self.name)
    }

    /// Ends it at once, as a crash would. An error if it had ended by itself before.
    pub(super) async fn kill(&mut self) -> Result<()> {
        if let Some(status) = self.ended()? {
            return Err(self.ended_by_itself(status));
        }
        self.child.kill().await.with_context(|| format!("cannot kill {}", self.name))
    }

    /// Asks it to stop, and kills it if it hasn't after `limit`. It is gone in any case, and an error says what was
    /// wrong with it.
    pub(super) async fn stop(mut self, limit: Duration) -> Result<()> {
        if let Some(status) = self.ended()? {
            return Err(self.ended_by_itself(status));
        }
        // `None` if it has ended since then.
        let Some(process) = self.child.id() else { return Ok(()) };
        signal("TERM", &process.to_string()).await?;
        if timeout(limit, self.child.wait()).await.is_err() {
            self.child.kill().await.with_context(|| format!("cannot stop {}", self.name))?;
            bail!("{} didn't stop in {} s, so it was killed", self.name, limit.as_secs_f32());
        }
        Ok(())
    }
}
