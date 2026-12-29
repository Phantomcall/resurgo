//! Notes when the old worker was off. After a power cut, it is off at once. After the other faults it runs on, until
//! Lifeline cuts its power, and Quorum doesn't take Lifeline's word for that.

use std::time::Duration;

use anyhow::{Context, Result};
use tokio::task::JoinSet;
use tokio::time::{MissedTickBehavior, interval};

use super::Stop;
use crate::lab::{Power, State};
use crate::time::now_ns;

/// Each question takes some 50 milliseconds. The new copy needs a few hundred to answer.
const EVERY: Duration = Duration::from_millis(50);
/// How many can wait for an answer. More of them would only be a burden for a host that is slow already.
const AT_ONCE: usize = 10;

/// The old worker's power after the fault.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    /// The last moment at which it was certainly on.
    pub on_ns: Option<u64>,
    /// The first moment at which it was certainly off. `None` if it never was.
    pub off_ns: Option<u64>,
}

/// The next question doesn't wait for the last one. If one slow answer held them up, the power would seem to go off
/// after the new copy took its first writes, and a good run would fail.
pub(super) async fn note(power: Power, worker: String, mut stop: Stop) -> Result<Seen> {
    let (mut seen, mut asked, mut every) = (Seen::default(), JoinSet::new(), interval(EVERY));
    every.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            () = stop.asked() => return Ok(seen),
            Some(answer) = asked.join_next() => match answer.context("a question crashed")? {
                (_, Ok(State::Off)) => return Ok(Seen { off_ns: Some(now_ns()), ..seen }),
                // It was on when it was asked. Nobody knows about now.
                (asked_ns, Ok(State::On)) => seen.on_ns = seen.on_ns.max(Some(asked_ns)),
                // No answer doesn't mean off. It is asked again.
                (_, Ok(State::Unknown) | Err(_)) => {}
            },
            _ = every.tick(), if asked.len() < AT_ONCE => {
                let (power, worker) = (power.clone(), worker.clone());
                asked.spawn(async move { (now_ns(), power.status(&worker).await) });
            }
        }
    }
}
