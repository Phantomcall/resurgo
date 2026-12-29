//! Notes when the old worker was off. After a power cut, it is off at once. After the other faults it runs on, until
//! Lifeline cuts its power, and Quorum doesn't take Lifeline's word for that.

use std::time::Duration;

use anyhow::Result;

use super::Stop;
use crate::lab::{Power, State};
use crate::time::now_ns;

/// Between two questions, each of which takes some 50 milliseconds. The new copy needs a few hundred to answer.
const EVERY: Duration = Duration::from_millis(20);

/// The first moment at which it was certainly off. `None` if it never was.
pub(super) async fn note(power: Power, worker: String, mut stop: Stop) -> Result<Option<u64>> {
    loop {
        // No answer doesn't mean off. It is asked again.
        if matches!(power.status(&worker).await, Ok(State::Off)) {
            return Ok(Some(now_ns()));
        }
        tokio::select! {
            () = stop.asked() => return Ok(None),
            () = tokio::time::sleep(EVERY) => {}
        }
    }
}
