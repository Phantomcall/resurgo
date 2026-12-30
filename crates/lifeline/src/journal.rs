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

use crate::cluster::{Machine, PROTECT, Port};
use crate::proxy::Heard;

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
    /// Every id the machine has had: points of these are its own. None when that is not known, after `state_dir` was
    /// replaced.
    #[serde(default)]
    pub ids: Option<Vec<String>>,
    /// The public ports that led to it.
    pub ports: Vec<Port>,
    /// Points that did not start.
    pub tried: Vec<String>,
    /// The restored machine.
    pub new_machine: Option<String>,
    /// It failed in a way that a new recovery, or protection, may follow without a person.
    pub may_retry: bool,
    /// The old copy was made sure not to run, and its record was removed or is `left_behind`.
    #[serde(default)]
    pub retired: bool,
    /// The old copy's record is still there: virtax wants it stopped, but removes it only once it has noticed that the
    /// worker is dead. Until then virtax lists two machines with this name, and only the newer one counts.
    #[serde(default)]
    pub left_behind: bool,
    /// In strict mode: the number of the snapshot in `point`, by which the proxy knows what came after it.
    #[serde(default)]
    pub snapshot: Option<u64>,
    /// In strict mode: what the new copy heard again.
    #[serde(default)]
    pub heard: Option<Heard>,
    /// The request was turned down before anything was done, so it says nothing about the machine.
    #[serde(default)]
    pub refused: bool,
    /// The worker was alive again before Lifeline asked for its power to be cut, so the machine was left where it was.
    /// This does not say that the machine is well: if the worker had restarted by itself, the machine started again
    /// without its memory. The next snapshot shows that, see `restarted`.
    #[serde(default)]
    pub called_off: bool,
    /// The workers whose power this recovery asked to be cut, and when. Saved before asking, so it may not have happened.
    #[serde(default)]
    pub cuts: BTreeMap<String, Timestamp>,
    /// The recovery before it failed and left points that a person may still want.
    #[serde(default)]
    pub after_failure: bool,
    /// Nothing was tried: the machine had started again without its memory, although no recovery was under way. `point`
    /// is its last good one.
    #[serde(default)]
    pub restarted: bool,
}

impl Recovery {
    pub fn step(&self) -> Step {
        self.steps.last().map_or(Step::Suspected, |last| last.step)
    }

    pub fn is_running(&self) -> bool {
        self.result == Outcome::Running
    }

    /// The id of the last copy of the machine that this recovery knows of, and the worker it was on.
    pub fn newest_copy(&self) -> (&str, Option<&str>) {
        match &self.new_machine {
            Some(id) => (id, self.to.as_deref()),
            None => (&self.old.id, self.from.as_deref()),
        }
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
        } else if self.restarted {
            format!(
                "run `resurgo restore {name}` to go back to that snapshot, without what {name} did since. To go on \
                 without the old memory, take the label {PROTECT} off, and put it back 5 seconds later"
            )
        } else if self.step() == Step::Fencing {
            format!("fix the power control of {from}, then run `resurgo restore {name}`")
        } else if self.point.is_none() {
            format!("start {from} again. {name} then starts without its memory, and is protected again")
        } else if self.step() == Step::Choosing {
            format!("bring a worker back or free some room on one, then run `resurgo restore {name}`")
        } else if self.step() == Step::Rerouting {
            format!("check {name} itself, or run `resurgo restore {name}` to start it from its snapshot again")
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

/// The boot that a machine's good points are of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Boot {
    /// The machine's id. A restored copy has another.
    pub machine: String,
    pub boot: String,
    /// The newest point known to be of this boot.
    pub point: String,
    pub made: SystemTime,
    /// The boot of each point that was checked, oldest first.
    #[serde(default)]
    pub checked: Vec<(String, String)>,
}

impl Boot {
    /// Whether this point is known to have a good memory in it.
    pub fn knows(&self, point: &str) -> bool {
        self.point == point || self.checked.iter().any(|(known, _)| known == point)
    }

    /// The boot that a machine restored from this point is in. None when that was never checked.
    pub fn of(&self, point: &str) -> Option<&str> {
        let checked = self.checked.iter().rfind(|(known, _)| known == point).map(|(_, boot)| boot);
        checked.or((self.point == point).then_some(&self.boot)).map(String::as_str)
    }
}

pub struct Journal {
    dir: PathBuf,
    /// The last id given out.
    last: Mutex<u64>,
    /// By machine, as in `released.json`.
    released: Mutex<BTreeMap<String, Released>>,
    released_file: PathBuf,
    /// By machine, as in `boots.json`.
    boots: Mutex<BTreeMap<String, Boot>>,
    boots_file: PathBuf,
}

/// What the file holds, or nothing when there is none.
fn read_map<T: serde::de::DeserializeOwned>(file: &Path) -> Result<BTreeMap<String, T>> {
    match fs::read(file) {
        Ok(text) => serde_json::from_slice(&text).with_context(|| format!("{} is damaged", file.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error).with_context(|| format!("cannot read {}", file.display())),
    }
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
        let boots_file = state_dir.join("boots.json");
        let journal = Self {
            dir,
            last: Mutex::new(0),
            released: Mutex::new(read_map(&released_file)?),
            released_file,
            boots: Mutex::new(read_map(&boots_file)?),
            boots_file,
        };
        let last = journal.load()?.iter().filter_map(|one| one.id.strip_prefix("rec_")?.parse().ok()).max();
        *journal.last.lock().unwrap() = last.unwrap_or(0);
        Ok(journal)
    }

    /// Machines and disks carry the id for longer than a state directory may last, so it comes from the clock (in ms):
    /// a new directory then repeats none. Later ids are always higher.
    pub fn new_id(&self) -> String {
        let clock = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
        let mut last = self.last.lock().unwrap();
        *last = clock.max(*last + 1);
        format!("rec_{:04}", *last)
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

    pub fn boot(&self, machine: &str) -> Option<Boot> {
        self.boots.lock().unwrap().get(machine).cloned()
    }

    /// Notes that `point`, taken at `made`, is of the machine with this id in this boot. Remembers the last `keep` points.
    pub fn save_boot(
        &self,
        machine: &str,
        id: &str,
        boot: &str,
        (point, made): (&str, SystemTime),
        keep: usize,
    ) -> Result<()> {
        let mut all = self.boots.lock().unwrap();
        let mut checked = all.remove(machine).map(|last| last.checked).unwrap_or_default();
        checked.retain(|(known, _)| known != point);
        checked.push((point.to_owned(), boot.to_owned()));
        checked.drain(..checked.len().saturating_sub(keep));
        let boot = Boot { machine: id.to_owned(), boot: boot.to_owned(), point: point.to_owned(), made, checked };
        all.insert(machine.to_owned(), boot);
        replace(&self.boots_file, &*all)
    }

    /// The machine may start again: a person wants that.
    pub fn forget_boot(&self, machine: &str) -> Result<()> {
        let mut all = self.boots.lock().unwrap();
        if all.remove(machine).is_some() { replace(&self.boots_file, &*all) } else { Ok(()) }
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
            let one: Recovery =
                serde_json::from_slice(&text).with_context(|| format!("{} is damaged", path.display()))?;
            all.push(one);
        }
        all.sort_by(|a, b| (a.id.len(), &a.id).cmp(&(b.id.len(), &b.id)));
        Ok(all)
    }
}
