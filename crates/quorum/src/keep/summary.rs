//! Saves the outcome of a run as `summary.json`, for the report.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::Serialize;

use super::folder::Folder;
use super::load::Saved;
use crate::judge::{Judgement, Outcome};
use crate::run::harder::Event;
use crate::run::plan::Fault;

/// The format is a shared contract, in section 8 of the PRD. Tell the others before you change it.
#[derive(Serialize)]
struct Summary<'a> {
    run: &'a str,
    fault: Fault,
    /// The second event of a harder case. The report never sees one of those.
    #[serde(skip_serializing_if = "Option::is_none")]
    then: Option<Event>,
    strict: bool,
    seed: u64,
    commit: &'a str,
    fault_at: Timestamp,
    first_good_answer_ms: Option<u64>,
    first_confirmed_write_ms: Option<u64>,
    data_lost_ms: Option<u64>,
    writes_confirmed: u64,
    /// From "1" to "5".
    promises: BTreeMap<usize, String>,
    /// Why each promise has its outcome, with the same numbers.
    reasons: BTreeMap<usize, &'a str>,
    /// What no promise covers, but should not happen.
    strange: &'a [String],
    recovery: Option<&'a str>,
    result: String,
}

pub(super) fn save(folder: &Folder, saved: &Saved, judged: &Judgement) -> Result<()> {
    let Saved { plan, evidence, recovery } = saved;
    let numbers = judged.numbers;
    let summary = Summary {
        run: &plan.run,
        fault: plan.fault,
        then: plan.second.map(|second| second.event),
        strict: plan.strict,
        seed: plan.seed,
        commit: &plan.commit,
        fault_at: Timestamp::from_nanosecond(evidence.fault_ns.into()).context("the fault has no valid time")?,
        first_good_answer_ms: numbers.first_good_answer_ms,
        first_confirmed_write_ms: numbers.first_confirmed_write_ms,
        data_lost_ms: numbers.data_lost_ms,
        writes_confirmed: numbers.writes_confirmed,
        promises: (1..).zip(judged.promises.iter().map(|verdict| verdict.outcome.to_string())).collect(),
        reasons: (1..).zip(judged.promises.iter().map(|verdict| verdict.reason.as_str())).collect(),
        strange: &judged.strange,
        recovery: recovery.as_deref(),
        result: if judged.passed { Outcome::Pass } else { Outcome::Fail }.to_string(),
    };
    folder.write_json(Folder::SUMMARY, &summary)
}
