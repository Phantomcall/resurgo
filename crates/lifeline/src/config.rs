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
    /// Hold every reply until a snapshot covers it. Needs the strict proxy.
    pub strict: bool,
    /// Where the strict proxy takes Lifeline's calls.
    #[serde(default = "proxy")]
    pub proxy: String,
    pub state_dir: PathBuf,
    /// Where the status API listens. Lifeline does not use it itself.
    #[allow(dead_code)]
    pub status_listen: String,
    #[serde(default)]
    pub power: BTreeMap<String, PowerCommands>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerCommands {
    pub off: String,
    /// Used by Quorum. Lifeline never turns a worker on.
    #[allow(dead_code)]
    pub on: String,
    pub status: String,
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
        assert_eq!(config.power["worker-0"].off, "scripts/power off worker-0");
    }

    #[test]
    fn a_misspelt_setting_and_a_useless_keep_ready_are_refused() {
        let good = include_str!("../../../resurgo.toml");
        assert!(Config::parse(&good.replace("strict ", "strickt ")).is_err());
        assert!(Config::parse(&good.replace("keep_ready      = 3", "keep_ready = 0")).is_err());
    }
}
