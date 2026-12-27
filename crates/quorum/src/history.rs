//! Reads the two accounts that every verdict compares: what the clients were told, and what the service still has.
//!
//! Both are refused whole when anything in them is damaged or missing. A line that was skipped could be the one that
//! shows a lost write, and the run would pass.
//!
//! The formats are in section 8 of the PRD. They are read here with types of our own, not with those of the programs
//! that write them, so that a mistake there is not repeated here.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::BufRead;

use serde::{Deserialize, Deserializer};

/// One attempt of a client to write. A write that is tried again has several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub client: String,
    /// The client's own number for the write. Together with the client's name, it says which write this is.
    pub seq: u64,
    /// Nanoseconds since 1970 on the host's clock, as is `end_ns`.
    pub start_ns: u64,
    pub end_ns: u64,
    pub answer: Answer,
}

/// What the client was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The write is saved, at this place in the service's log.
    Confirmed { index: u64 },
    /// The write certainly did not happen.
    Failed,
    /// It may have happened or not, for example after a timeout. It is no proof of anything, either way.
    Unknown,
}

/// One write that the service has.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Stored {
    pub index: u64,
    pub client: String,
    pub seq: u64,
}

/// Evidence that cannot be used: where it is wrong, and how.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Damage {
    pub place: String,
    pub what: String,
}

impl fmt::Display for Damage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.place, self.what)
    }
}

impl std::error::Error for Damage {}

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

/// Reads the history of one run, in the order it was written. `file` is its name, for messages.
///
/// An empty history is not damaged. It says that nobody wrote anything, and what that proves is not decided here.
pub fn calls(file: &str, run: &str, mut text: impl BufRead) -> Result<Vec<Call>, Damage> {
    let mut calls = Vec::new();
    let mut clients: HashMap<String, Due> = HashMap::new();
    let mut line = String::new();
    for number in 1_u64.. {
        let damage = |what| Damage { place: format!("{file}, line {number}"), what };
        line.clear();
        if text.read_line(&mut line).map_err(|error| damage(format!("cannot read it: {error}")))? == 0 {
            break;
        }
        // The clients end every line, so whoever wrote this one was stopped before it was done.
        if !line.ends_with('\n') {
            return Err(damage("the file ends in the middle of this line, so calls may be missing".into()));
        }
        let call = call(&line, run).map_err(damage)?;
        clients.entry(call.client.clone()).or_default().follow(&call).map_err(damage)?;
        calls.push(call);
    }
    Ok(calls)
}

fn call(line: &str, run: &str) -> Result<Call, String> {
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

/// What a client does next. It makes one call at a time, starts with write 1, and goes on to the next write only once
/// the last one is confirmed. So a call that breaks this order shows that lines are missing.
struct Due {
    seq: u64,
    /// When its last call ended.
    after_ns: u64,
}

impl Default for Due {
    fn default() -> Self {
        Self { seq: 1, after_ns: 0 }
    }
}

impl Due {
    fn follow(&mut self, call: &Call) -> Result<(), String> {
        let client = &call.client;
        if call.seq != self.seq {
            return Err(format!(
                "{client} sent write {} when write {} was due, so lines are missing",
                call.seq, self.seq
            ));
        }
        if call.start_ns < self.after_ns {
            return Err(format!("{client} made this call before its last one ended, so the clock was set back"));
        }
        self.after_ns = call.end_ns;
        if matches!(call.answer, Answer::Confirmed { .. }) {
            self.seq += 1;
        }
        Ok(())
    }
}

/// Reads the service's whole log, as `GET /log?from=0` answers it. `file` is its name, for messages.
pub fn stored(file: &str, text: &str) -> Result<Vec<Stored>, Damage> {
    let damage = |place: String, what| Damage { place, what };
    let writes: Vec<Stored> = serde_json::from_str(text)
        .map_err(|error| damage(format!("{file}, column {}", error.column()), not_agreed(&error)))?;
    let mut seen = HashSet::new();
    for (place, write) in (0_u64..).zip(&writes) {
        // The service numbers its writes from 0 without a gap, so another number shows that some are missing here.
        if write.index != place {
            return Err(damage(format!("{file}, write {place}"), format!("it has index {}", write.index)));
        }
        if !seen.insert((&write.client, write.seq)) {
            let what = format!("write {} of {} is stored twice", write.seq, write.client);
            return Err(damage(format!("{file}, write {place}"), what));
        }
    }
    Ok(writes)
}

/// What is wrong with the format, without the position that serde adds: `Damage` says where it is.
fn not_agreed(error: &serde_json::Error) -> String {
    let said = error.to_string();
    let what = said.rsplit_once(" at line ").map_or(said.as_str(), |(what, _)| what);
    format!("not in the agreed format: {what}")
}
