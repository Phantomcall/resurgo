//! `resurgo.toml`, the settings file every part of Resurgo shares.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Deserializer};

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// How often each protected machine is captured. Zero means back to back.
    #[serde(deserialize_with = "duration")]
    pub snapshot_every: Duration,
    /// How many ready points to keep for each machine.
    pub keep_ready: usize,
    /// How long a worker has to stay dead before Lifeline acts.
    #[serde(deserialize_with = "duration")]
    pub confirm_after: Duration,
    /// Virtax's own `dead_after`: how long a worker can be cut off and still look alive. Virtax does not tell it, so it
    /// has to be the same as in `cluster.toml`, or longer.
    #[serde(default = "dead_after", deserialize_with = "duration")]
    pub dead_after: Duration,
    /// How long a server may give no answer at all before Lifeline cuts its power, whatever virtax says. When the power
    /// is off already, Lifeline does not wait for this.
    #[serde(default = "silent_after", deserialize_with = "duration")]
    pub silent_after: Duration,
    /// Where Lifeline asks each server for an answer, five times a second. Nothing should listen there: the server's own
    /// kernel then says "refused", which is all that Lifeline wants to know. On port 22, newer SSH servers take that for an
    /// attack and lock this host out.
    #[serde(default = "watch_port")]
    pub watch_port: u16,
    /// Lose no write that was confirmed. Needs the strict proxy.
    pub strict: bool,
    /// Where the strict proxy takes Lifeline's calls.
    #[serde(default = "proxy")]
    pub proxy: String,
    pub state_dir: PathBuf,
    /// Where the status API listens. Lifeline does not use it itself.
    pub status_listen: String,
    #[serde(default)]
    pub power: BTreeMap<String, PowerCommands>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerCommands {
    pub off: String,
    /// Used by Quorum. Lifeline never turns a worker on.
    pub on: String,
    pub status: String,
}

/// What virtax uses when `cluster.toml` does not say.
fn dead_after() -> Duration {
    Duration::from_secs(30)
}

fn silent_after() -> Duration {
    Duration::from_secs(3)
}

/// "Discard", which nobody has used for decades.
fn watch_port() -> u16 {
    9
}

fn proxy() -> String {
    "http://127.0.0.1:7700".to_owned()
}

fn duration<'de, D: Deserializer<'de>>(from: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(from)?;
    humantime::parse_duration(&text).map_err(serde::de::Error::custom)
}

impl Config {
    pub fn read(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read the settings file {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("{} is not valid", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text)?;
        // Each kept point stops memory layers from merging, and virtax allows 64 of them.
        ensure!((1..=16).contains(&config.keep_ready), "keep_ready has to be between 1 and 16");
        // Workers report every 10 seconds, so virtax cannot sensibly run with less.
        ensure!(config.dead_after >= Duration::from_secs(15), "dead_after has to be at least 15s, as in cluster.toml");
        // A busy network can lose a second.
        ensure!(config.silent_after >= Duration::from_secs(1), "silent_after has to be at least 1s");
        ensure!(config.watch_port != 22, "watch_port can't be 22: SSH servers lock out a host that asks that often");
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_in_the_repository_is_valid() {
        let config = Config::parse(include_str!("../../../resurgo.toml")).unwrap();
        assert_eq!(config.snapshot_every, Duration::from_secs(5));
        assert_eq!(config.keep_ready, 3);
        assert_eq!(config.dead_after, Duration::from_secs(30), "virtax's default, unless the file says otherwise");
        assert_eq!(config.power["worker-0"].off, "scripts/power off worker-0");
    }

    #[test]
    fn a_misspelt_setting_and_a_useless_keep_ready_are_refused() {
        let good = include_str!("../../../resurgo.toml");
        assert!(Config::parse(&good.replace("strict ", "strickt ")).is_err());
        assert!(Config::parse(&good.replace("keep_ready      = 3", "keep_ready = 0")).is_err());
        let with = |dead_after| Config::parse(&format!("dead_after = \"{dead_after}\"\n{good}"));
        assert_eq!(with("15s").unwrap().dead_after, Duration::from_secs(15));
        assert!(with("5s").is_err());
        assert_eq!(Config::parse(good).unwrap().silent_after, Duration::from_secs(3));
        assert!(Config::parse(&good.replace("silent_after    = \"3s\"", "silent_after = \"500ms\"")).is_err());
        let line = "watch_port      = 9\n";
        assert_eq!(Config::parse(&good.replace(line, "")).unwrap().watch_port, 9);
        let asks_on = |port| Config::parse(&good.replace(line, &format!("watch_port = {port}\n")));
        assert_eq!(asks_on(7).unwrap().watch_port, 7);
        assert!(asks_on(22).is_err());
    }
}
