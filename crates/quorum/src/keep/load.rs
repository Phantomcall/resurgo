//! Turns the files of a saved run back into evidence, and refuses damaged ones.

use jiff::Timestamp;
use serde::Deserialize;
use serde::de::DeserializeOwned;

use super::folder::Folder;
use super::moments::Moments;
use crate::damage::{Damage, not_agreed};
use crate::evidence::{Evidence, Probe};
use crate::run::harder::Event;
use crate::run::plan::Plan;
use crate::watch::suspicion::{self, Suspicion};
use crate::{history, stored};

/// A saved run, ready to be judged.
#[derive(Clone, Debug)]
pub struct Saved {
    pub plan: Plan,
    pub evidence: Evidence,
    /// The id of Lifeline's recovery. `None` if it never started one.
    pub recovery: Option<String>,
}

/// All that Quorum needs of `recovery.json`.
#[derive(Deserialize)]
struct Recovery {
    id: String,
    /// Whether Lifeline gave it up because the worker was alive again. Then it cut no power, and restored nothing.
    #[serde(default)]
    called_off: bool,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    step: String,
    at: Timestamp,
}

pub fn load(folder: &Folder) -> Result<Saved, Damage> {
    let plan: Plan = needed(folder, Folder::PLAN)?;
    if plan.run != folder.run() {
        return Err(damage(Folder::PLAN, format!("it belongs to run {}, not {}", plan.run, folder.run())));
    }
    let moments: Moments = needed(folder, Folder::MOMENTS)?;
    let Some(fault_ns) = moments.fault_ns else {
        return Err(damage(Folder::MOMENTS, "the run ended before its fault, so there is nothing to judge"));
    };
    let Some(counted) = moments.counted else {
        return Err(damage(Folder::MOMENTS, "the run broke off, so its files may miss their ends"));
    };
    let calls = |file, counted| history::read(file, &plan.run, counted, text(folder, file)?.as_bytes());
    let log = read(folder, Folder::STORED)?;
    let recovery: Option<Recovery> = json(folder, Folder::RECOVERY)?;
    // What didn't happen excuses nothing.
    let second = plan.second.filter(|_| moments.second_ns.is_some()).map(|second| second.event);
    let restoring_ns = recovery.as_ref().and_then(restoring_ns);
    let evidence = Evidence {
        strict: plan.strict,
        fault_ns,
        power_off_ns: moments.power_off_ns,
        still_on_ns: moments.still_on_ns,
        restoring_ns,
        // Without the difference between the clocks, the snapshot's time can't be compared with anything.
        snapshot_ns: moments.snapshot.zip(moments.clock).map(|(snapshot, clock)| snapshot.began_ns(clock)),
        returned: moments.returned,
        called_off: second == Some(Event::OldWorkerReturns)
            && moments.power_off_ns.is_none()
            && restoring_ns.is_none()
            && says_called_off(folder, &plan, recovery.as_ref())?,
        helped: second == Some(Event::NewWorkerDies),
        calls: calls(Folder::HISTORY, counted.clients)?,
        direct: calls(Folder::DIRECT, counted.direct)?,
        probes: probes(&text(folder, Folder::PROBE)?, counted.probes)?,
        stored: log.map(|log| stored::read(Folder::STORED, plan.load.value_bytes, &log)).transpose()?,
    };
    Ok(Saved { plan, evidence, recovery: recovery.map(|recovery| recovery.id) })
}

/// It works on the host, so its clock is the one of all other times.
fn restoring_ns(recovery: &Recovery) -> Option<u64> {
    let step = recovery.steps.iter().find(|step| step.step == "restoring")?;
    step.at.as_nanosecond().try_into().ok()
}

/// Lifeline has to say so itself. If it crashed, or never noticed anything, the old copy goes on just the same.
fn says_called_off(folder: &Folder, plan: &Plan, recovery: Option<&Recovery>) -> Result<bool, Damage> {
    // There is no record if it was called off before the first step.
    let Some(recovery) = recovery else {
        let log = read(folder, Folder::LIFELINE_LOG)?.unwrap_or_default();
        return Ok(suspicion::last(&log, &plan.worker) == Some(Suspicion::Dropped));
    };
    Ok(recovery.called_off)
}

fn probes(text: &str, counted: u64) -> Result<Vec<Probe>, Damage> {
    let mut probes = Vec::new();
    for (number, line) in (1..).zip(text.lines()) {
        let probe = serde_json::from_str(line)
            .map_err(|error| damage(&format!("{}, line {number}", Folder::PROBE), not_agreed(&error)))?;
        probes.push(probe);
    }
    if probes.len() as u64 != counted {
        return Err(damage(Folder::PROBE, format!("it has {} lines, but the probe counted {counted}", probes.len())));
    }
    Ok(probes)
}

fn needed<T: DeserializeOwned>(folder: &Folder, file: &str) -> Result<T, Damage> {
    json(folder, file)?.ok_or_else(|| damage(file, "it is missing"))
}

fn json<T: DeserializeOwned>(folder: &Folder, file: &str) -> Result<Option<T>, Damage> {
    let parse = |text: String| serde_json::from_str(&text).map_err(|error| damage(file, not_agreed(&error)));
    read(folder, file)?.map(parse).transpose()
}

fn text(folder: &Folder, file: &str) -> Result<String, Damage> {
    read(folder, file)?.ok_or_else(|| damage(file, "it is missing"))
}

fn read(folder: &Folder, file: &str) -> Result<Option<String>, Damage> {
    folder.read(file).map_err(|error| damage(file, format!("{error:#}")))
}

fn damage(place: &str, what: impl Into<String>) -> Damage {
    Damage { place: place.into(), what: what.into() }
}
