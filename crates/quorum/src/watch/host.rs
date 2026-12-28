//! Records how busy the host is, once a second. The host is a rented machine itself, and on 27 December it was so slow
//! that one recovery took 65.7 seconds. Without this, Resurgo would get the blame.

use std::fs::{self, File};
use std::io::Write;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Serialize;

use super::Stop;
use crate::time::now_ns;

const EVERY: Duration = Duration::from_secs(1);
const FILE: &str = "/proc/stat";

/// The last second, in percent of all processors.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
struct Second {
    at_ns: u64,
    /// The host wanted to work, but whoever rents it out gave the processor to somebody else. This is `st` in `vmstat`.
    stolen: f64,
    /// Nothing to do but wait for the disk. This is `wa` in `vmstat`.
    waiting: f64,
}

/// What the kernel has counted since it started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Counted {
    all: u64,
    stolen: u64,
    waiting: u64,
}

pub(super) async fn record(mut out: File, mut stop: Stop) -> Result<()> {
    let mut before = look()?;
    loop {
        tokio::select! {
            () = stop.asked() => return Ok(()),
            () = tokio::time::sleep(EVERY) => {}
        }
        let now = look()?;
        let line = serde_json::to_string(&between(before, now, now_ns()))?;
        out.write_all(format!("{line}\n").as_bytes()).context("cannot save how busy the host is")?;
        before = now;
    }
}

fn look() -> Result<Counted> {
    let text = fs::read_to_string(FILE).with_context(|| format!("cannot read {FILE}"))?;
    counted(&text).with_context(|| format!("{FILE} is not as expected"))
}

/// Its first line has the times of all processors together: user, nice, system, idle, iowait, irq, softirq, steal. The
/// two after them are already in the first two.
fn counted(text: &str) -> Option<Counted> {
    let times = text.lines().next()?.strip_prefix("cpu ")?;
    let times: Vec<u64> = times.split_whitespace().take(8).map(|time| time.parse().ok()).collect::<Option<_>>()?;
    Some(Counted { all: times.iter().sum(), stolen: *times.get(7)?, waiting: times[4] })
}

fn between(before: Counted, now: Counted, at_ns: u64) -> Second {
    let all = now.all.saturating_sub(before.all).max(1);
    // The kernel may count the waiting time backwards a little.
    let percent = |now: u64, before: u64| (now.saturating_sub(before) as f64 * 1000.0 / all as f64).round() / 10.0;
    Second { at_ns, stolen: percent(now.stolen, before.stolen), waiting: percent(now.waiting, before.waiting) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_the_same_as_vmstat() {
        let before = counted("cpu  100 0 50 800 40 0 0 10 70 0\ncpu0 1 2 3").unwrap();
        assert_eq!(before, Counted { all: 1_000, stolen: 10, waiting: 40 });
        let now = counted("cpu  130 0 60 1100 65 0 0 45 90 0\n").unwrap();
        assert_eq!(between(before, now, 7), Second { at_ns: 7, stolen: 8.8, waiting: 6.3 });
        assert_eq!(between(before, before, 7), Second { at_ns: 7, stolen: 0.0, waiting: 0.0 });
        assert_eq!(counted("cpu  1 2 3"), None);
        assert_eq!(counted("intr 1 2 3 4 5 6 7 8"), None);
        look().unwrap();
    }
}
