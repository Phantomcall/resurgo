//! Notes when each snapshot was made, as they appear.
//!
//! Only the restored one counts, and only Lifeline says which that is. But by then, virtax can be slow because a worker
//! just died, and Lifeline removes old snapshots. So its time should be known before.

use std::time::Duration;

use anyhow::Result;
use tokio::time::sleep;

use super::Stop;
use crate::keep::Snapshot;
use crate::lab::Vx;

/// Lifeline keeps the newest three. In strict mode, that is only a second or two each, and some are never noted. But
/// the worker's death ends that, and the last three then stay until the recovery is done.
const EVERY: Duration = Duration::from_millis(500);

pub(super) async fn note(vx: Vx, label: String, mut stop: Stop) -> Result<Vec<Snapshot>> {
    let mut seen: Vec<Snapshot> = Vec::new();
    loop {
        // Without an answer, the next question has to do.
        for point in vx.points(&label).await.unwrap_or_default() {
            if seen.iter().all(|snapshot| snapshot.point != point.id) {
                seen.push(point.try_into()?);
            }
        }
        tokio::select! {
            () = stop.asked() => return Ok(seen),
            () = sleep(EVERY) => {}
        }
    }
}
