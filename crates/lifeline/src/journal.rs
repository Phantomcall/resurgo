//! Recoveries saved to disk, so that a crashed Lifeline carries on from the step it was at.
//!
//! One JSON file per recovery, replaced whole: a file is either the old version or the new one, never half of each.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::cluster::{Machine, Port};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Suspected,
    Fencing,
    Choosing,
    Retiring,
    Restoring,
    Rerouting,
    Done,
}

impl Step {
    pub fn name(self) -> &'static str {
        match self {
            Self::Suspected => "suspected",
            Self::Fencing => "fencing",
            Self::Choosing => "choosing",
            Self::Retiring => "retiring",
            Self::Restoring => "restoring",
            Self::Rerouting => "rerouting",
            Self::Done => "done",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepAt {
    pub step: Step,
    pub at: Timestamp,
}

/// One machine being brought back. The first fields are what `GET /v1/recoveries` shows.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recovery {
    pub id: String,
    pub machine: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub point: Option<String>,
    pub result: Outcome,
    /// Why it failed.
    pub reason: Option<String>,
    pub steps: Vec<StepAt>,

    /// The `resurgo restore` request it answers. None when a worker's death started it.
    pub request: Option<String>,
    /// The only point to use, when the request named one.
    pub only_point: Option<String>,
    /// The machine as it was, for its name, labels and nets.
    pub old: Machine,
    /// The public ports that led to it.
    pub ports: Vec<Port>,
    /// Points that did not start.
    pub tried: Vec<String>,
    /// The restored machine.
    pub new_machine: Option<String>,
    /// It failed in a way that a new recovery, or protection, may follow without a person.
    pub may_retry: bool,
}

impl Recovery {
    pub fn step(&self) -> Step {
        self.steps.last().map_or(Step::Suspected, |last| last.step)
    }

    pub fn is_running(&self) -> bool {
        self.result == Outcome::Running
    }

    /// A person has to act before this machine is protected again.
    pub fn blocks(&self) -> bool {
        self.result == Outcome::Failed && !self.may_retry
    }

    /// What that person should do.
    pub fn advice(&self) -> String {
        let name = &self.machine;
        let from = self.from.as_deref().unwrap_or("its worker");
        if self.may_retry {
            "nothing to do: Lifeline carries on by itself".to_owned()
        } else if self.step() == Step::Fencing {
            format!("fix the power control of {from}, then run `resurgo restore {name}`")
        } else if self.point.is_none() {
            format!("start {from} again. {name} then starts without its memory, and is protected again")
        } else {
            format!("fix the cause, then run `resurgo restore {name}`")
        }
    }
}

/// The newest point of a machine whose replies the strict proxy was told to release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Released {
    pub point: String,
    pub made: SystemTime,
}

pub struct Journal {
    dir: PathBuf,
    next: Mutex<u32>,
    /// By machine, as in `released.json`.
    released: Mutex<BTreeMap<String, Released>>,
    released_file: PathBuf,
}

/// Replaces the file whole. Returns once the new version would survive a power cut.
fn replace(path: &Path, value: &impl Serialize) -> Result<()> {
    let part = path.with_extension("part");
    let write = || -> std::io::Result<()> {
        let mut file = File::create(&part)?;
        file.write_all(&serde_json::to_vec_pretty(value)?)?;
        file.sync_all()?;
        fs::rename(&part, path)?;
        File::open(path.parent().unwrap_or(Path::new(".")))?.sync_all()
    };
    write().with_context(|| format!("cannot save {}", path.display()))
}

impl Journal {
    pub fn open(state_dir: &Path) -> Result<Self> {
        let dir = state_dir.join("recoveries");
        fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
        let released_file = state_dir.join("released.json");
        let released = match fs::read(&released_file) {
            Ok(text) => {
                serde_json::from_slice(&text).with_context(|| format!("{} is damaged", released_file.display()))?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
            Err(error) => return Err(error).with_context(|| format!("cannot read {}", released_file.display())),
        };
        let journal = Self { dir, next: Mutex::new(1), released: Mutex::new(released), released_file };
        let last = journal.load()?.iter().filter_map(|one| one.id.strip_prefix("rec_")?.parse().ok()).max();
        *journal.next.lock().unwrap() = last.unwrap_or(0) + 1;
        Ok(journal)
    }

    pub fn new_id(&self) -> String {
        let mut next = self.next.lock().unwrap();
        let id = format!("rec_{:04}", *next);
        *next += 1;
        id
    }

    /// Returns once the recovery would survive a power cut.
    pub fn save(&self, recovery: &Recovery) -> Result<()> {
        replace(&self.dir.join(format!("{}.json", recovery.id)), recovery)
    }

    /// The point that this machine must never go back behind in strict mode.
    pub fn released(&self, machine: &str) -> Option<Released> {
        self.released.lock().unwrap().get(machine).cloned()
    }

    /// To be saved before the proxy is told, so that no crash can hide that replies went out.
    pub fn release(&self, machine: &str, released: Released) -> Result<()> {
        let mut all = self.released.lock().unwrap();
        all.insert(machine.to_owned(), released);
        replace(&self.released_file, &*all)
    }

    /// Every recovery, oldest first.
    pub fn load(&self) -> Result<Vec<Recovery>> {
        let mut all = Vec::new();
        for entry in fs::read_dir(&self.dir).with_context(|| format!("cannot read {}", self.dir.display()))? {
            let path = entry?.path();
            if path.extension().is_none_or(|extension| extension != "json") {
                continue;
            }
            let text = fs::read(&path).with_context(|| format!("cannot read {}", path.display()))?;
            let one: Recovery = serde_json::from_slice(&text)
                .with_context(|| format!("{} is damaged. Move it away to carry on without it", path.display()))?;
            all.push(one);
        }
        all.sort_by(|a, b| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)));
        Ok(all)
    }
}
