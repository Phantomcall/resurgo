//! Shows once a second what the clients and the probe see, for `quorum demo`. It reads the run's own files while they
//! grow, so the screen says the same as the evidence that is judged later.

use std::fs::File;
use std::io::Read;
use std::time::Duration;

use anyhow::Result;
use serde::Deserialize;
use tokio::time::{Instant, sleep_until};

use super::Stop;
use crate::evidence::Probe;
use crate::run::say::{Tone, paint, say};
use crate::time::now_ns;

/// An older answer says nothing about now. The probe asks each 200 ms, but waits a whole second for an answer, so right
/// after the fault the last one it has is still a good one. While all is well, they come at most 460 ms apart.
const FRESH: Duration = Duration::from_millis(600);

/// `fault` is how long it still takes until the fault. The seconds are counted from there.
pub(super) async fn show(history: File, probe: File, fault: Duration, mut stop: Stop) -> Result<()> {
    let mut seen = Seen::of(history, probe);
    let begun = Instant::now();
    let (before, part) = (fault.as_secs() as i64, Duration::from_nanos(fault.subsec_nanos().into()));
    for second in 0.. {
        tokio::select! {
            () = stop.asked() => break,
            () = sleep_until(begun + part + Duration::from_secs(second)) => {}
        }
        let service = seen.look(now_ns())?;
        let from_fault = second as i64 - before;
        // At 0, the run itself says what happens.
        if from_fault != 0 {
            say(&line(from_fault, seen.confirmed, &service));
        }
    }
    Ok(())
}

fn line(second: i64, confirmed: u64, service: &str) -> String {
    format!("{second:>4} s {confirmed:>7} writes confirmed   service: {service}")
}

struct Seen {
    history: Tail,
    probe: Tail,
    /// Writes that the clients were told are saved.
    confirmed: u64,
    /// The last request of the probe that is done.
    last: Option<Probe>,
    /// Whether the service answered when somebody last looked.
    answered: bool,
}

impl Seen {
    fn of(history: File, probe: File) -> Self {
        Self { history: Tail::of(history), probe: Tail::of(probe), confirmed: 0, last: None, answered: true }
    }

    /// Reads what is new, and says how the service is now.
    fn look(&mut self, now_ns: u64) -> Result<String> {
        #[derive(Deserialize)]
        struct Call {
            result: String,
        }
        for line in self.history.added()? {
            self.confirmed += u64::from(serde_json::from_str::<Call>(&line)?.result == "ok");
        }
        if let Some(line) = self.probe.added()?.last() {
            self.last = Some(serde_json::from_str(line)?);
        }
        let Some(last) = &self.last else { return Ok("not asked yet".into()) };
        let fresh = Duration::from_nanos(now_ns.saturating_sub(last.end_ns)) <= FRESH;
        let before = std::mem::replace(&mut self.answered, last.started_at.is_some() && fresh);
        Ok(match (before, self.answered) {
            (_, false) => paint(Tone::Bad, "no answer"),
            (false, true) => paint(Tone::Good, "ANSWERS AGAIN"),
            (true, true) => "answers".into(),
        })
    }
}

/// A file that others still write to.
struct Tail {
    file: File,
    /// The beginning of a line that isn't whole yet.
    rest: String,
}

impl Tail {
    fn of(file: File) -> Self {
        Self { file, rest: String::new() }
    }

    /// The lines that were added since the last time.
    fn added(&mut self) -> Result<Vec<String>> {
        self.file.read_to_string(&mut self.rest)?;
        let whole = self.rest.rfind('\n').map_or(0, |end| end + 1);
        let rest = self.rest.split_off(whole);
        let lines = std::mem::replace(&mut self.rest, rest);
        Ok(lines.lines().map(str::to_owned).collect())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::NamedTempFile;

    use super::Seen;

    const MS: u64 = 1_000_000;

    fn probe(end_ms: u64, started_at: &str) -> String {
        format!("{{\"start_ns\":0,\"end_ns\":{},\"started_at\":{started_at}}}\n", end_ms * MS)
    }

    #[test]
    fn an_old_answer_says_nothing_about_now() {
        let (history, mut answers) = (NamedTempFile::new().unwrap(), NamedTempFile::new().unwrap());
        let mut seen = Seen::of(history.reopen().unwrap(), answers.reopen().unwrap());
        assert_eq!(seen.look(0).unwrap(), "not asked yet");
        answers.write_all(probe(1_000, "\"a\"").as_bytes()).unwrap();
        assert_eq!(seen.look(1_600 * MS).unwrap(), "answers");
        // The request that the fault swallowed is still waiting, so there is nothing new.
        assert_eq!(seen.look(1_601 * MS).unwrap(), "no answer");
        answers.write_all(probe(2_600, "null").as_bytes()).unwrap();
        assert_eq!(seen.look(2_601 * MS).unwrap(), "no answer");
        answers.write_all(probe(3_000, "\"b\"").as_bytes()).unwrap();
        assert_eq!(seen.look(3_100 * MS).unwrap(), "ANSWERS AGAIN");
        assert_eq!(seen.look(3_200 * MS).unwrap(), "answers");
    }

    /// The clients write while it reads.
    #[test]
    fn a_line_counts_once_it_is_whole() {
        let (mut history, answers) = (NamedTempFile::new().unwrap(), NamedTempFile::new().unwrap());
        let mut seen = Seen::of(history.reopen().unwrap(), answers.reopen().unwrap());
        let mut confirmed = |text: &str| {
            history.write_all(text.as_bytes()).unwrap();
            seen.look(0).unwrap();
            seen.confirmed
        };
        assert_eq!(confirmed("{\"result\":\"ok\"}\n{\"result\":\"unknown\"}\n{\"resu"), 1);
        assert_eq!(confirmed("lt\":\"ok\"}"), 1);
        assert_eq!(confirmed("\n"), 2);
        assert_eq!(confirmed(""), 2);
    }
}
