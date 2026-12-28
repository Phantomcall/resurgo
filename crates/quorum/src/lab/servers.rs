//! Asks the cluster's servers over SSH, for what virtax can't tell or can't prove.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Result, bail};
use tokio::process::Command;

use super::command;

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub struct Servers {
    ssh: PathBuf,
    key: PathBuf,
}

impl Servers {
    /// `ssh` is the program, and `key` is the file with the private key that `scripts/` made.
    pub fn new(ssh: impl Into<PathBuf>, key: &Path) -> Self {
        Self { ssh: ssh.into(), key: key.into() }
    }

    /// A command that runs a line of shell on a server.
    pub(super) fn command(&self, server: &str, line: &str) -> Result<Command> {
        // As `scripts/power` has them.
        let address = match server {
            "ctl-0" => "10.77.0.10",
            "worker-0" => "10.77.0.20",
            "worker-1" => "10.77.0.21",
            _ => bail!("there is no server called {server}"),
        };
        let mut command = Command::new(&self.ssh);
        command.arg("-i").arg(&self.key);
        // The servers get new host keys whenever the cluster is built.
        for option in ["StrictHostKeyChecking=no", "UserKnownHostsFile=/dev/null", "LogLevel=ERROR"] {
            command.args(["-o", option]);
        }
        // Never ask a person for anything, and give up soon on a server that is off.
        command.args(["-o", "BatchMode=yes", "-o", "ConnectTimeout=3"]);
        command.arg(format!("ubuntu@{address}")).arg(line);
        Ok(command)
    }

    /// How many machines a worker's kernel really runs. Virtax's list only says what should be there, and its
    /// `virtax-vmm` processes include spare ones.
    pub async fn machines(&self, worker: &str) -> Result<u64> {
        let command = self.command(worker, "sudo -n ls /sys/kernel/debug/kvm")?;
        let list = command::good(&format!("list the machines in {worker}'s kernel"), command, "", LIMIT).await?;
        // Each machine has a folder there, such as 4711-12: the process, and its handle for the machine.
        let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
        let machine =
            |name: &&str| name.split_once('-').is_some_and(|(process, handle)| number(process) && number(handle));
        Ok(list.split_whitespace().filter(machine).count() as u64)
    }
}
