//! Asks virtax, with its own program `vx`.

use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::process::Command;

use super::command;
use crate::keep::Snapshot;

/// Where `scripts/` puts virtax's API: on ctl-0.
const API: &str = "10.77.0.10";
/// Virtax answers in a few milliseconds. When a worker has just died, some answers take seconds.
const LIMIT: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub struct Vx {
    program: PathBuf,
    key: Key,
}

/// The cluster's key. Whoever has it can do anything to the cluster, so it is never shown.
struct Key(String);

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("(not shown)")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worker {
    pub name: String,
    /// Such as "alive" or "dead". Virtax needs about 10 seconds to notice that a worker died.
    pub health: String,
}

impl Vx {
    pub fn new(program: &Path, key: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(key).with_context(|| format!("cannot read the cluster's key, {}", key.display()))?;
        Ok(Self { program: program.into(), key: Key(text.trim().into()) })
    }

    /// Lets a program talk to virtax. The key goes in its environment, because everyone on the host can see arguments.
    pub fn let_in(&self, command: &mut Command) {
        command.env("VIRTAX_API", API).env("VIRTAX_API_KEY", &self.key.0);
    }

    /// Runs `vx` with these words, and reads its answer.
    pub async fn ask<T: DeserializeOwned>(&self, words: &[&str]) -> Result<T> {
        let what = format!("vx {}", words.join(" "));
        let mut command = Command::new(&self.program);
        command.args(words).arg("--json");
        self.let_in(&mut command);
        let answer = command::good(&what, command, "", LIMIT).await?;
        serde_json::from_str(&answer).with_context(|| format!("`{what}` gave an answer that can't be read"))
    }

    pub async fn workers(&self) -> Result<Vec<Worker>> {
        #[derive(Deserialize)]
        struct Nodes {
            members: Vec<Node>,
        }
        #[derive(Deserialize)]
        struct Node {
            kind: String,
            name: String,
            /// The control server has none.
            health: Option<String>,
        }
        let nodes: Nodes = self.ask(&["node", "list"]).await?;
        let workers = nodes.members.into_iter().filter(|node| node.kind == "worker");
        let read = |Node { name, health, .. }: Node| {
            let health = health.with_context(|| format!("virtax doesn't say how {name} is"))?;
            Ok(Worker { name, health })
        };
        workers.map(read).collect()
    }

    /// When virtax made a snapshot, by ctl-0's clock.
    pub async fn snapshot(&self, point: &str) -> Result<Snapshot> {
        #[derive(Deserialize)]
        struct Point {
            made: Timestamp,
        }
        let Point { made } = self.ask(&["point", "get", point]).await?;
        let made_ns = made.as_nanosecond().try_into().context("the snapshot has no valid time")?;
        Ok(Snapshot { point: point.into(), made_ns })
    }
}
