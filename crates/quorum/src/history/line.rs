//! Turns one line of the history into a call, or says why it can't be one.

use serde::{Deserialize, Deserializer};

use super::call::{Answer, Call};
use crate::damage::not_agreed;

/// One line of the history, as the load clients write it.
#[derive(Deserialize)]
struct Line {
    run: String,
    client: String,
    seq: u64,
    #[serde(rename = "op")]
    _op: Op,
    start_ns: u64,
    end_ns: u64,
    result: Outcome,
    #[serde(deserialize_with = "nullable")]
    index: Option<u64>,
}

/// Any other operation is refused, because the checks would not know what it means.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Op {
    Write,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Ok,
    Failed,
    Unknown,
}

/// A plain `Option` would accept a missing field. The contract says that it is there, and `null` without a value.
fn nullable<'de, D: Deserializer<'de>>(from: D) -> Result<Option<u64>, D::Error> {
    Option::deserialize(from)
}

pub(super) fn parse(line: &str, run: &str) -> Result<Call, String> {
    let line: Line = serde_json::from_str(line).map_err(|error| not_agreed(&error))?;
    if line.run != run {
        return Err(format!("it belongs to run {}, not {run}", line.run));
    }
    if line.end_ns < line.start_ns {
        return Err("the call ends before it starts, so the clock was set back".into());
    }
    let answer = match (line.result, line.index) {
        (Outcome::Ok, Some(index)) => Answer::Confirmed { index },
        (Outcome::Ok, None) => return Err("the write is confirmed, but has no index".into()),
        (_, Some(_)) => return Err("the write is not confirmed, but has an index".into()),
        (Outcome::Failed, None) => Answer::Failed,
        (Outcome::Unknown, None) => Answer::Unknown,
    };
    Ok(Call { client: line.client, seq: line.seq, start_ns: line.start_ns, end_ns: line.end_ns, answer })
}
