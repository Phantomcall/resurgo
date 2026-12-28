//! Runs Jason's load clients inside Quorum, so that their own count says whether the history is whole.

use std::fs::File;
use std::time::Duration;

use anyhow::Result;

use super::Stop;
use crate::history::Totals;
use crate::run::plan::Plan;

pub(super) fn plan(plan: &Plan, service: &str) -> resurgo_load::Plan {
    resurgo_load::Plan {
        target: format!("http://{service}"),
        run: plan.run.clone(),
        clients: plan.load.clients,
        prefix: "c".into(),
        timeout: Duration::from_millis(plan.load.timeout_ms),
        value_bytes: plan.load.value_bytes,
        pause: Duration::from_millis(plan.load.pause_ms),
    }
}

pub(super) async fn write(plan: resurgo_load::Plan, history: File, stop: Stop) -> Result<Totals> {
    let resurgo_load::Totals { ok, failed, unknown } = resurgo_load::run(plan, history, stop.0).await?;
    Ok(Totals { confirmed: ok, failed, unknown })
}
