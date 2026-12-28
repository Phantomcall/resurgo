//! Waits for Lifeline's recovery, and finds out which moment it went back to. Nobody helps it.

use anyhow::Result;
use tokio::time::{Duration, Instant, sleep};

use super::say;
use super::wait::until;
use crate::keep::{Folder, Snapshot};
use crate::lab::Vx;
use crate::watch::{Lifeline, Recovery, Watch};

const EVERY: Duration = Duration::from_millis(100);
/// Virtax can be slow for a while after a worker died.
const ANSWER: Duration = Duration::from_secs(20);

/// Waits until Lifeline says that it is done, or `limit` is over, and saves its record. One that failed isn't the end,
/// because Lifeline may try again.
pub async fn wait(lifeline: &Lifeline, folder: &Folder, limit: Duration) -> Result<Option<Recovery>> {
    let end = Instant::now() + limit;
    loop {
        let recovery = lifeline.recovery(folder.run())?;
        let done = recovery.as_ref().is_some_and(|recovery| recovery.result == "done");
        if done || Instant::now() >= end {
            match &recovery {
                Some(Recovery { id, result, text, .. }) => {
                    folder.write(Folder::RECOVERY, text)?;
                    say(&format!("Lifeline's recovery {id} is {result}"));
                }
                None => say("Lifeline started no recovery"),
            }
            return Ok(recovery);
        }
        sleep(EVERY).await;
    }
}

/// When the restored snapshot was made. `label` is on all snapshots of the machine, and `seen` noted them so far.
///
/// One that appeared just before the fault may not be noted, if virtax gave no answer since. Then virtax is asked again.
/// Without the time, the judge can't check the first promise, but it can check the others.
pub async fn snapshot(
    vx: &Vx,
    label: &str,
    seen: Watch<Vec<Snapshot>>,
    recovery: Option<&Recovery>,
) -> Result<Option<Snapshot>> {
    let seen = seen.stop().await?;
    let Some(restored) = recovery.and_then(|recovery| recovery.point.as_ref()) else { return Ok(None) };
    if let Some(noted) = seen.into_iter().find(|snapshot| snapshot.point == *restored) {
        return Ok(Some(noted));
    }
    // Any answer will do. If the snapshot isn't in it, then it was removed, and doesn't come back.
    let look = async || vx.points(label).await.map(Some);
    match until("virtax to say when the restored snapshot was made", ANSWER, look).await {
        Ok(points) => match points.into_iter().find(|point| point.id == *restored) {
            Some(point) => Ok(Some(point.try_into()?)),
            None => {
                say(&format!("the restored snapshot {restored} is gone, so nobody knows when it was made"));
                Ok(None)
            }
        },
        Err(error) => {
            say(&format!("{error:#}"));
            Ok(None)
        }
    }
}
