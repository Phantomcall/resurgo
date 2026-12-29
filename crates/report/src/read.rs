//! Reads the saved runs, and refuses any that are broken or contradict themselves.

use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path};

use jiff::Timestamp;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{Problem, replies};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fault {
    Power,
    Network,
    Pause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Pass,
    Fail,
    NotRun,
}

/// `results/<run>/summary.json`, as agreed in section 8 of the PRD. Written by Quorum.
#[derive(Debug, Clone, Deserialize)]
struct Summary {
    run: String,
    fault: Fault,
    strict: bool,
    seed: u64,
    commit: String,
    fault_at: Timestamp,
    /// `null` when the service never answered again.
    #[serde(deserialize_with = "nullable")]
    first_good_answer_ms: Option<u64>,
    /// `null` when the new copy never confirmed a write.
    #[serde(deserialize_with = "nullable")]
    first_confirmed_write_ms: Option<u64>,
    /// `null` when it could not be measured.
    #[serde(deserialize_with = "nullable")]
    data_lost_ms: Option<u64>,
    writes_confirmed: u64,
    promises: BTreeMap<String, Outcome>,
    /// Quorum's reason for each promise's outcome. A run that was saved without them can still be shown.
    #[serde(default)]
    reasons: BTreeMap<String, String>,
    /// Damage in the service's log that no promise is about. Any of it fails the run.
    #[serde(default)]
    strange: Vec<String>,
    /// `null` when Lifeline never started a recovery.
    #[serde(deserialize_with = "nullable")]
    recovery: Option<String>,
    result: Outcome,
}

/// `results/<run>/recovery.json`: one entry of `GET /v1/recoveries`, saved with the run.
#[derive(Debug, Deserialize)]
struct Recovery {
    id: String,
    machine: String,
    /// Null after `resurgo restore` for a machine that Lifeline didn't know.
    from: Option<String>,
    to: Option<String>,
    steps: Vec<RecoveryStep>,
}

#[derive(Debug, Deserialize)]
struct RecoveryStep {
    step: String,
    at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Timeline {
    pub machine: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub steps: Vec<Step>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Step {
    pub step: String,
    /// Milliseconds after the fault.
    pub after_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Run {
    pub run: String,
    /// Made after the code freeze, so it is part of the published results.
    pub counted: bool,
    pub fault: Fault,
    pub strict: bool,
    pub seed: u64,
    pub commit: String,
    pub fault_at: Timestamp,
    pub first_good_answer_ms: Option<u64>,
    /// Later than the first answer in strict mode, because the reply waits for a snapshot of the new copy.
    pub first_confirmed_write_ms: Option<u64>,
    pub data_lost_ms: Option<u64>,
    pub writes_confirmed: u64,
    /// Promises 1 to 5, in order.
    pub promises: [Outcome; 5],
    /// Why, for each of them, in Quorum's words.
    pub reasons: [Option<String>; 5],
    /// Damage in the service's log that no promise is about.
    pub strange: Vec<String>,
    pub result: Outcome,
    pub recovery: Option<String>,
    pub timeline: Option<Timeline>,
    /// How long each write waited that was confirmed before the fault, in milliseconds. Empty when nobody knows.
    #[serde(skip)]
    pub(crate) waited_ms: Vec<u64>,
}

impl Run {
    pub fn passed(&self) -> bool {
        self.result == Outcome::Pass
    }

    /// The numbers of the promises with this outcome. Promise 5 only counts in strict mode.
    pub(crate) fn with(&self, outcome: Outcome) -> Vec<usize> {
        (1..=5).filter(|n| (*n < 5 || self.strict) && self.promises[n - 1] == outcome).collect()
    }

    /// Why a run failed although it broke no promise. A run with broken ones needs no other cause.
    pub(crate) fn other_cause(&self) -> &'static str {
        if !self.strange.is_empty() {
            "no promise was broken, but the service's log is damaged"
        } else if !self.with(Outcome::NotRun).is_empty() {
            "no promise was broken, but not all of them could be checked"
        } else {
            "no promise was broken, but the run did not finish properly"
        }
    }
}

/// A run that ended before Quorum could judge it, such as one that somebody stopped.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BrokenOff {
    pub run: String,
    /// In Quorum's words, from the run's `broke-off.txt`.
    pub why: String,
}

pub struct Saved {
    /// Oldest first.
    pub runs: Vec<Run>,
    /// By name. They have no verdict, so they are listed but never counted.
    pub broken_off: Vec<BrokenOff>,
    /// `manual-…` folders: tests made by hand before Quorum existed.
    pub manual: usize,
}

/// A plain `Option` would accept a missing field. The contract says every field is present.
fn nullable<'de, D, T>(from: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(from)
}

pub fn runs(folder: &Path, counted_from: Timestamp) -> Result<Saved, Vec<Problem>> {
    let cant_read = |e: std::io::Error| vec![Problem::new("results/", format!("Can't read it: {e}"))];
    let mut saved = Saved { runs: Vec::new(), broken_off: Vec::new(), manual: 0 };
    let mut problems = Vec::new();
    for entry in fs::read_dir(folder).map_err(cant_read)? {
        let entry = entry.map_err(cant_read)?;
        if !entry.path().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("manual-") {
            saved.manual += 1;
            continue;
        }
        if let Some(why) = broke_off(&entry.path()) {
            saved.broken_off.push(BrokenOff { run: name, why });
            continue;
        }
        let mut run = match run(&entry.path(), &name, counted_from) {
            Ok(run) => run,
            Err(found) => {
                problems.extend(found);
                continue;
            }
        };
        match replies::before(run.fault_at, &entry.path()) {
            Ok(waited) => run.waited_ms = waited,
            Err(what) => problems.push(Problem::new(format!("results/{name}/history.jsonl"), what)),
        }
        saved.runs.push(run);
    }
    if !problems.is_empty() {
        problems.sort_by(|a, b| a.place.cmp(&b.place));
        return Err(problems);
    }
    saved.runs.sort_by(|a, b| (a.fault_at, &a.run).cmp(&(b.fault_at, &b.run)));
    saved.broken_off.sort_by(|a, b| a.run.cmp(&b.run));
    Ok(saved)
}

/// Why the run has no verdict, if Quorum said so. A run that has one is read like any other.
fn broke_off(folder: &Path) -> Option<String> {
    if folder.join("summary.json").exists() {
        return None;
    }
    let why = fs::read_to_string(folder.join("broke-off.txt")).ok()?;
    let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
    (!why.is_empty()).then(|| why.trim_end_matches('.').to_owned())
}

/// Quorum saves its harder cases there: a second thing goes wrong during the recovery. They never count.
const HARDER: &str = "results/manual-harder-cases";

/// Reads one saved run. `id` is its name, or its folder. `root` is the repository's folder.
pub fn one(root: &Path, id: &str, counted_from: Timestamp) -> Result<Run, Vec<Problem>> {
    let name = Path::new(id).file_name().unwrap_or_default().to_string_lossy();
    let folder = root.join("results").join(&*name);
    if !name.is_empty() && !folder.is_dir() && root.join(HARDER).join(&*name).is_dir() {
        let what =
            "It is one of the harder cases, and the report leaves those out. Its verdict is in `summary.json` there.";
        return Err(vec![Problem::new(format!("{HARDER}/{name}"), what)]);
    }
    if name.is_empty() || name.starts_with("manual-") || !folder.is_dir() {
        let mut saved: Vec<_> = fs::read_dir(root.join("results"))
            .map_err(|e| vec![Problem::new("results/", format!("Can't read it: {e}"))])?
            .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
            .filter(|name| !name.starts_with("manual-") && root.join("results").join(name).is_dir())
            .collect();
        saved.sort();
        let next = match saved.as_slice() {
            [] => "No run is saved yet. Quorum saves them there.".to_owned(),
            [.., last] => format!("Quorum saved no run with that name. The last one there is `{last}`."),
        };
        return Err(vec![Problem::new(format!("results/{name}"), next)]);
    }
    if let Some(why) = broke_off(&folder) {
        return Err(vec![Problem::new(
            format!("results/{name}"),
            format!("It broke off, so it has no verdict: {why}."),
        )]);
    }
    run(&folder, &name, counted_from)
}

fn run(folder: &Path, name: &str, counted_from: Timestamp) -> Result<Run, Vec<Problem>> {
    let place = format!("results/{name}/summary.json");
    let summary: Summary = match json(&folder.join("summary.json")) {
        Ok(Some(summary)) => summary,
        Ok(None) => {
            return Err(vec![Problem::new(
                place,
                "It is missing, so this run never finished. Find out why before you remove it: if Resurgo caused it, save it as a failed run.",
            )]);
        }
        Err(what) => return Err(vec![Problem::new(place, what)]),
    };

    let mut wrong = contradictions(&summary, name);
    let promises = promises(&summary.promises).unwrap_or_else(|what| {
        wrong.push(what);
        [Outcome::NotRun; 5]
    });
    let mut reasons = summary.reasons.clone();
    let reasons = std::array::from_fn(|n| reasons.remove(&(n + 1).to_string()));
    let mut problems: Vec<_> = wrong.into_iter().map(|what| Problem::new(&place, what)).collect();

    let timeline = match timeline(folder, &summary) {
        Ok(timeline) => timeline,
        Err(what) => {
            problems.push(Problem::new(format!("results/{name}/recovery.json"), what));
            None
        }
    };
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(Run {
        counted: summary.fault_at >= counted_from,
        run: summary.run,
        fault: summary.fault,
        strict: summary.strict,
        seed: summary.seed,
        commit: summary.commit,
        fault_at: summary.fault_at,
        first_good_answer_ms: summary.first_good_answer_ms,
        first_confirmed_write_ms: summary.first_confirmed_write_ms,
        data_lost_ms: summary.data_lost_ms,
        writes_confirmed: summary.writes_confirmed,
        promises,
        reasons,
        strange: summary.strange,
        result: summary.result,
        recovery: summary.recovery,
        timeline,
        waited_ms: Vec::new(),
    })
}

/// `Ok(None)` when there is no such file.
fn json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map(Some).map_err(|e| format!("Not in the agreed format: {e}")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("Can't read it: {e}")),
    }
}

fn promises(given: &BTreeMap<String, Outcome>) -> Result<[Outcome; 5], String> {
    if !given.keys().map(String::as_str).eq(["1", "2", "3", "4", "5"]) {
        let keys: Vec<_> = given.keys().map(String::as_str).collect();
        return Err(format!("`promises` must have exactly 1 to 5, but it has: {}", keys.join(", ")));
    }
    let mut all = given.values().copied();
    Ok(std::array::from_fn(|_| all.next().unwrap_or(Outcome::NotRun)))
}

/// A run that disagrees with itself must never become a number in the README.
fn contradictions(s: &Summary, folder: &str) -> Vec<String> {
    let mut wrong = Vec::new();
    if s.run != folder {
        wrong.push(format!("It says it is run `{}`, but its folder is `{folder}`.", s.run));
    }
    if s.commit.trim().is_empty() {
        wrong.push("`commit` is empty, so nobody can tell which code was tested.".into());
    }
    if s.result == Outcome::NotRun {
        wrong.push("`result` must be pass or fail.".into());
    }
    if s.result == Outcome::Pass {
        for (number, outcome) in &s.promises {
            let applies = number != "5" || s.strict;
            if applies && *outcome != Outcome::Pass {
                let state = if *outcome == Outcome::Fail { "failed" } else { "was not checked" };
                wrong.push(format!("`result` is pass, but promise {number} {state}."));
            }
        }
    }
    if let (Outcome::Pass, Some(first)) = (s.result, s.strange.first()) {
        wrong.push(format!("`result` is pass, but the service's log is damaged: {first}"));
    }
    if let Some(key) = s.reasons.keys().find(|key| !s.promises.contains_key(*key)) {
        wrong.push(format!("`reasons` has one for promise {key}, but there is no such promise."));
    }
    if s.result == Outcome::Pass && s.first_confirmed_write_ms.is_none() {
        wrong.push(
            "`result` is pass, but `first_confirmed_write_ms` is null: the new copy never confirmed a write.".into(),
        );
    }
    if !s.strict && s.promises.get("5").is_some_and(|p| *p != Outcome::NotRun) {
        wrong.push("Promise 5 has a result, but this run was not in strict mode. It must be not_run.".into());
    }
    if s.promises.get("4") == Some(&Outcome::Pass) && s.first_good_answer_ms.is_none() {
        wrong.push("Promise 4 passed, but `first_good_answer_ms` is null: the service never answered.".into());
    }
    wrong
}

fn timeline(folder: &Path, summary: &Summary) -> Result<Option<Timeline>, String> {
    let Some(recovery) = json::<Recovery>(&folder.join("recovery.json"))? else {
        return Ok(None);
    };
    if summary.recovery.as_ref() != Some(&recovery.id) {
        let expected = summary.recovery.as_deref().unwrap_or("none");
        return Err(format!("It is recovery `{}`, but summary.json names `{expected}`.", recovery.id));
    }
    let mut steps: Vec<Step> = Vec::new();
    for RecoveryStep { step, at } in recovery.steps {
        let after_ms = at.as_millisecond() - summary.fault_at.as_millisecond();
        if after_ms < steps.last().map_or(0, |last| last.after_ms) {
            return Err(format!("Step `{step}` is earlier than the fault or the step before it. Check the clocks."));
        }
        steps.push(Step { step, after_ms });
    }
    Ok(Some(Timeline { machine: recovery.machine, from: recovery.from, to: recovery.to, steps }))
}
