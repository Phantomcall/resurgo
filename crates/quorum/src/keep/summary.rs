//! Saves the outcome of a run twice: `summary.json` for the report, and `verdicts.txt` with the reasons for people.

use std::collections::BTreeMap;
use std::fmt::Write;

use anyhow::{Context, Result};
use jiff::Timestamp;
use serde::Serialize;

use super::folder::Folder;
use super::load::Saved;
use crate::judge::{Judgement, Outcome};
use crate::run::plan::Fault;

/// The format is a shared contract, in section 8 of the PRD. Tell the others before you change it.
#[derive(Serialize)]
struct Summary<'a> {
    run: &'a str,
    fault: Fault,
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
    recovery: Option<&'a str>,
    result: String,
}

pub(super) fn save(folder: &Folder, saved: &Saved, judged: &Judgement) -> Result<()> {
    let Saved { plan, evidence, recovery } = saved;
    let numbers = judged.numbers;
    let summary = Summary {
        run: &plan.run,
        fault: plan.fault,
        strict: plan.strict,
        seed: plan.seed,
        commit: &plan.commit,
        fault_at: Timestamp::from_nanosecond(evidence.fault_ns.into()).context("the fault has no valid time")?,
        first_good_answer_ms: numbers.first_good_answer_ms,
        first_confirmed_write_ms: numbers.first_confirmed_write_ms,
        data_lost_ms: numbers.data_lost_ms,
        writes_confirmed: numbers.writes_confirmed,
        promises: (1..).zip(judged.promises.iter().map(|verdict| verdict.outcome.to_string())).collect(),
        recovery: recovery.as_deref(),
        result: result(judged).to_string(),
    };
    folder.write(Folder::VERDICTS, &reasons(judged))?;
    folder.write_json(Folder::SUMMARY, &summary)
}

fn reasons(judged: &Judgement) -> String {
    let mut text = String::new();
    for (number, verdict) in (1..).zip(&judged.promises) {
        let _ = writeln!(text, "Promise {number}, {verdict}");
    }
    for strange in &judged.strange {
        let _ = writeln!(text, "Strange: {strange}");
    }
    let _ = writeln!(text, "The run: {}", result(judged));
    text
}

fn result(judged: &Judgement) -> Outcome {
    if judged.passed { Outcome::Pass } else { Outcome::Fail }
}
