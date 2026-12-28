//! Asks virtax, with its own program `vx`.

use std::collections::HashMap;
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

#[derive(Clone, Debug)]
pub struct Vx {
    program: PathBuf,
    key: Key,
}

/// The cluster's key. Whoever has it can do anything to the cluster, so it is never shown.
#[derive(Clone)]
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

/// A snapshot. Virtax calls it a point.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Point {
    pub id: String,
    /// When it was made, by ctl-0's clock.
    pub made: Timestamp,
    /// Whether it is fully in the shared storage. Before that, it can't be restored.
    pub ready: bool,
}

impl TryFrom<Point> for Snapshot {
    type Error = std::num::TryFromIntError;

    fn try_from(Point { id, made, .. }: Point) -> Result<Self, Self::Error> {
        Ok(Self { point: id, made_ns: made.as_nanosecond().try_into()? })
    }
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
        self.ask_within(LIMIT, words).await
    }

    /// The same for what takes longer, such as starting a machine.
    pub async fn ask_within<T: DeserializeOwned>(&self, limit: Duration, words: &[&str]) -> Result<T> {
        let answer = self.run(limit, words, &["--json"]).await?;
        serde_json::from_str(&answer)
            .with_context(|| format!("`vx {}` gave an answer that can't be read", words.join(" ")))
    }

    /// Runs `vx` for what it does, not for what it says.
    pub async fn tell(&self, limit: Duration, words: &[&str]) -> Result<()> {
        self.run(limit, words, &[]).await.map(drop)
    }

    /// All that virtax has of one kind, such as "machine".
    pub async fn list<T: DeserializeOwned>(&self, kind: &str) -> Result<Vec<T>> {
        let mut answer: HashMap<String, serde_json::Value> = self.ask(&[kind, "list"]).await?;
        let list = answer.remove(&format!("{kind}s")).with_context(|| format!("`vx {kind} list` has no {kind}s"))?;
        serde_json::from_value(list).with_context(|| format!("`vx {kind} list` gave an answer that can't be read"))
    }

    /// Messages show only `words`, and not `format`, which is always the same.
    async fn run(&self, limit: Duration, words: &[&str], format: &[&str]) -> Result<String> {
        let mut command = Command::new(&self.program);
        command.args(words).args(format);
        self.let_in(&mut command);
        command::good(&format!("vx {}", words.join(" ")), command, "", limit).await
    }

    /// The text without the cluster's key, if that was in it.
    pub fn without_key(&self, text: &str) -> Option<String> {
        text.contains(&self.key.0).then(|| text.replace(&self.key.0, "(the cluster's key)"))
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

    /// The snapshots with this label.
    pub async fn points(&self, label: &str) -> Result<Vec<Point>> {
        #[derive(Deserialize)]
        struct Points {
            points: Vec<Point>,
        }
        let Points { points } = self.ask(&["point", "list", "--label", label]).await?;
        Ok(points)
    }
}
