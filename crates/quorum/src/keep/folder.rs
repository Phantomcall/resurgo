//! The folder of one run, and the names of its files.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

/// `results/<run>/`, or a run's folder among the harder cases or the measurements.
#[derive(Clone, Debug)]
pub struct Folder {
    run: String,
    path: PathBuf,
}

const RUNS: &str = "results";
/// The report counts nothing in a folder whose name begins with `manual-`, and these must never be counted.
const HARDER: &str = "results/manual-harder-cases";
const COSTS: &str = "results/manual-snapshot-cost";

impl Folder {
    /// What the run was going to do.
    pub const PLAN: &str = "plan.json";
    /// When everything happened.
    pub const MOMENTS: &str = "moments.json";
    /// What the clients were told. The load clients write it.
    pub const HISTORY: &str = "history.jsonl";
    /// What was said to the writes that were sent straight to the old copy's address.
    pub const DIRECT: &str = "direct.jsonl";
    /// What the probe saw.
    pub const PROBE: &str = "probe.jsonl";
    /// How busy the host was. A slow host explains a slow recovery.
    pub const HOST: &str = "host.jsonl";
    /// The settings that Lifeline ran with, and what it said.
    pub const LIFELINE: &str = "lifeline.toml";
    pub const LIFELINE_LOG: &str = "lifeline.log";
    /// What the strict proxy said. Only a run in strict mode has one.
    pub const PROXY_LOG: &str = "proxy.log";
    /// The service's whole log, exactly as it answered.
    pub const STORED: &str = "stored.json";
    /// Lifeline's own record of the recovery. The report makes the run's timeline from it.
    pub const RECOVERY: &str = "recovery.json";
    /// Why the run has no outcome, if it broke off.
    pub const BROKE_OFF: &str = "broke-off.txt";
    /// The outcome and its reasons, for the report.
    pub const SUMMARY: &str = "summary.json";
    /// What a measurement of `quorum cost` was going to do. It has this instead of a plan, so nobody can replay it as a
    /// run.
    pub const MEASUREMENT: &str = "measurement.json";
    /// What it measured.
    pub const COST: &str = "cost.json";
    /// Where all measurements are.
    pub(crate) const COSTS: &str = COSTS;

    /// Makes the folder of a new run. `root` is the repository's folder. A run that exists is never written over.
    pub fn create(root: &Path, run: &str) -> Result<Self> {
        Self::create_in(&root.join(RUNS), run)
    }

    /// The same for one of the harder cases.
    pub fn create_harder(root: &Path, run: &str) -> Result<Self> {
        Self::create_in(&root.join(HARDER), run)
    }

    /// The same for a measurement of what snapshots cost.
    pub fn create_cost(root: &Path, run: &str) -> Result<Self> {
        Self::create_in(&root.join(COSTS), run)
    }

    fn create_in(place: &Path, run: &str) -> Result<Self> {
        let folder = Self::named(place, run)?;
        fs::create_dir_all(place).with_context(|| format!("cannot make {}", place.display()))?;
        fs::create_dir(&folder.path).with_context(|| format!("cannot make {}", folder.path.display()))?;
        Ok(folder)
    }

    /// Finds a saved run, also among the harder cases and the measurements.
    pub fn open(root: &Path, run: &str) -> Result<Self> {
        for place in [RUNS, HARDER, COSTS] {
            let folder = Self::named(&root.join(place), run)?;
            if folder.path.is_dir() {
                return Ok(folder);
            }
        }
        bail!("there is no run {run} in {}\nNext: ls results/ shows the saved ones", root.join(RUNS).display());
    }

    fn named(place: &Path, run: &str) -> Result<Self> {
        // The name goes into a path, and into the names of the clients and the machine.
        let fits = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if !run.strip_prefix("r-").is_some_and(|rest| !rest.is_empty() && rest.chars().all(fits)) {
            bail!(
                "{run:?} is not a run's name. Such a name looks like r-20261228-143000\nNext: ls results/ shows the saved ones"
            );
        }
        Ok(Self { run: run.into(), path: place.join(run) })
    }

    /// Where it is, seen from the repository's folder.
    pub fn place(&self, root: &Path) -> String {
        self.path.strip_prefix(root).unwrap_or(&self.path).display().to_string()
    }

    pub fn run(&self) -> &str {
        &self.run
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.path.join(file)
    }

    /// The file's text, or `None` if there is no such file.
    pub fn read(&self, file: &str) -> Result<Option<String>> {
        match fs::read_to_string(self.path(file)) {
            Ok(text) => Ok(Some(text)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).with_context(|| format!("cannot read {}", self.path(file).display())),
        }
    }

    /// Replaces the whole file at once, so that a crash leaves the old one or the new one, and never half of each.
    pub fn write(&self, file: &str, text: &str) -> Result<()> {
        let half = self.path(&format!("{file}.half"));
        let write = || {
            let mut out = File::create(&half)?;
            out.write_all(text.as_bytes())?;
            out.sync_all()?;
            fs::rename(&half, self.path(file))
        };
        write().with_context(|| format!("cannot write {}", self.path(file).display()))
    }

    /// Lets `change` look at each file, and saves what it gives back.
    pub fn change_all(&self, change: impl Fn(&str) -> Option<String>) -> Result<Vec<String>> {
        let mut changed = Vec::new();
        for entry in fs::read_dir(&self.path).with_context(|| format!("cannot read {}", self.path.display()))? {
            let file = entry?.file_name().to_string_lossy().into_owned();
            if let Some(text) = self.read(&file)?.as_deref().and_then(&change) {
                self.write(&file, &text)?;
                changed.push(file);
            }
        }
        Ok(changed)
    }

    pub fn write_json(&self, file: &str, value: &impl Serialize) -> Result<()> {
        let text = serde_json::to_string_pretty(value).with_context(|| format!("cannot write {file}"))?;
        self.write(file, &format!("{text}\n"))
    }

    /// Opens a file that grows line by line during the run. It must not exist yet.
    pub fn lines(&self, file: &str) -> Result<File> {
        let path = self.path(file);
        let opened = OpenOptions::new().append(true).create_new(true).open(&path);
        opened.with_context(|| format!("cannot make {}", path.display()))
    }
}
