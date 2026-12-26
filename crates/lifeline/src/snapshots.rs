//! Capturing one protected machine again and again, and clearing away what is no longer needed.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::{Instant, sleep, sleep_until};

use crate::cluster::*;
use crate::power::Power;
use crate::recover::{Context, usable};

/// A point that takes longer than this to become ready is given up.
const READY: Duration = Duration::from_secs(60);
/// Without a new snapshot for this long, someone has to know.
const STALE: Duration = Duration::from_secs(30);

/// Runs until it is aborted. One at a time: the next capture starts only once the last point is ready or given up.
pub async fn protect<C: Cluster, P: Power>(context: Arc<Context<C, P>>, machine: Machine) {
    let every = context.config.snapshot_every;
    tracing::info!(machine = machine.name, id = machine.id, ?every, "protecting");
    wait_for_the_last(&context.cluster, &machine).await;
    let mut due = Instant::now();
    let mut last_good = Instant::now();
    let mut alerted = false;
    loop {
        let worked = match capture(&context.cluster, &machine).await {
            Ok(()) => {
                if alerted {
                    tracing::info!(machine = machine.name, "snapshots work again");
                }
                last_good = Instant::now();
                alerted = false;
                true
            }
            Err(failure) => {
                tracing::warn!(machine = machine.name, "no snapshot: {failure}");
                if !alerted && last_good.elapsed() > STALE {
                    let seconds = last_good.elapsed().as_secs();
                    tracing::error!(machine = machine.name, seconds, "ALERT: no new snapshot for too long: {failure}");
                    alerted = true;
                }
                false
            }
        };
        if let Err(failure) = clear(&context.cluster, &machine.name, context.config.keep_ready).await {
            tracing::warn!(machine = machine.name, "cannot clear old points, trying again later: {failure}");
        }
        if every.is_zero() {
            if !worked {
                sleep(Duration::from_secs(1)).await;
            }
            continue;
        }
        due += every;
        let late = Instant::now().saturating_duration_since(due);
        if !late.is_zero() {
            let skipped = late.as_nanos().div_ceil(every.as_nanos()) as u32;
            tracing::warn!(machine = machine.name, skipped, "snapshots skipped: the last one took too long");
            due += every * skipped;
        }
        sleep_until(due).await;
    }
}

/// A Lifeline that ran before may have left a capture unfinished.
async fn wait_for_the_last<C: Cluster>(cluster: &C, machine: &Machine) {
    let points = insist("read the points", READY, || cluster.points(&machine.name)).await.unwrap_or_default();
    for point in points.iter().filter(|point| point.of == machine.id && point.state == PointState::Keeping) {
        let _ = insist("wait for a point", READY, || cluster.point_ready(&point.id)).await;
    }
}

async fn capture<C: Cluster>(cluster: &C, machine: &Machine) -> Answer<()> {
    let started = Instant::now();
    let point = tokio::time::timeout(READY, cluster.capture(machine))
        .await
        .unwrap_or_else(|_| Err(Failure::Later("the capture got no answer".into())))?;
    if let Err(failure) = insist("wait for the point", READY, || cluster.point_ready(&point)).await {
        let _ = insist("remove the point", Duration::from_secs(10), || cluster.remove_point(&point)).await;
        return Err(failure);
    }
    let ms = started.elapsed().as_millis() as u64;
    tracing::info!(machine = machine.name, point, ms, "snapshot ready");
    Ok(())
}

/// Keeps the newest ready points. Removes older ones, failed ones, and ones that never became ready.
pub async fn clear<C: Cluster>(cluster: &C, machine: &str, keep: usize) -> Answer<()> {
    let points = insist("read the points", Duration::from_secs(10), || cluster.points(machine)).await?;
    let ready = usable(points.clone());
    let newest = ready.first().map(|point| point.made);
    let unwanted = points.iter().filter(|point| match point.state {
        PointState::Ready => ready.iter().skip(keep).any(|old| old.id == point.id),
        PointState::Failed(_) => true,
        PointState::Keeping => newest.is_some_and(|newest| point.made < newest),
    });
    for point in unwanted {
        insist("remove a point", Duration::from_secs(10), || cluster.remove_point(&point.id)).await?;
    }
    Ok(())
}
