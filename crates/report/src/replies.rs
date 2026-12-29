//! How long clients waited for each reply, from a run's `history.jsonl`. It shows what strict mode costs.

use std::{fs, io::ErrorKind, path::Path};

use jiff::Timestamp;
use serde::Deserialize;

/// One call of the load clients, as agreed in section 8 of the PRD. The rest of the line is Quorum's business.
#[derive(Deserialize)]
struct Call {
    op: String,
    start_ns: i128,
    end_ns: i128,
    result: String,
}

/// The waiting time of each write that was confirmed before the fault, in milliseconds. After it, clients wait for the
/// recovery, and that is measured on its own. Empty when the run has no history.
pub fn before(fault: Timestamp, folder: &Path) -> Result<Vec<u64>, String> {
    let text = match fs::read_to_string(folder.join("history.jsonl")) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("Can't read it: {e}")),
    };
    let mut waited = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let call: Call =
            serde_json::from_str(line).map_err(|e| format!("Line {} is not in the agreed format: {e}", n + 1))?;
        if call.op != "write" || call.result != "ok" || call.end_ns > fault.as_nanosecond() {
            continue;
        }
        let took = u64::try_from(call.end_ns - call.start_ns)
            .map_err(|_| format!("Line {} was answered before it was sent. Check the clocks.", n + 1))?;
        waited.push(took.div_ceil(1_000_000));
    }
    Ok(waited)
}
