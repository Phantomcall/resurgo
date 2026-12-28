//! Looks whether the cluster is fit for a run. A run on a sick cluster says nothing about Resurgo.

use std::path::Path;

use anyhow::{Result, ensure};
use serde::Deserialize;

use super::earlier;
use super::limits::Limits;
use super::plan::Plan;
use crate::lab::{Lab, State};

/// Changes nothing. The error has everything that is wrong, each with what to do about it. `notes` is where each run has a
/// folder for Lifeline's notes.
pub async fn check(lab: &Lab, plan: &Plan, notes: &Path, limits: &Limits) -> Result<()> {
    let mut wrong = Vec::new();
    for other in lab.host.others()? {
        wrong.push(format!("this is still running, and has to end first: {other}"));
    }
    for server in ["ctl-0", "worker-0", "worker-1"] {
        match lab.power.status(server).await? {
            State::On => {}
            State::Off => wrong.push(format!("{server} is off. Turn it on with: scripts/power on {server}")),
            State::Unknown => {
                wrong.push(format!("nobody can tell whether {server} is on. Ask: scripts/power status {server}"))
            }
        }
    }
    // A server that is off can't answer the rest.
    if wrong.is_empty() {
        cluster(lab, plan, limits, &mut wrong).await?;
        for run in earlier::runs(lab, notes).await? {
            wrong.push(format!("run {run} left something in the cluster. Remove it with: quorum clean {run}"));
        }
    }
    ensure!(wrong.is_empty(), "the cluster isn't ready for a run:\n- {}", wrong.join("\n- "));
    Ok(())
}

async fn cluster(lab: &Lab, plan: &Plan, limits: &Limits, wrong: &mut Vec<String>) -> Result<()> {
    for worker in lab.vx.workers().await? {
        if worker.health != "alive" {
            wrong.push(format!(
                "virtax says that {} is {}. After a start, that takes up to a minute",
                worker.name, worker.health
            ));
        }
    }
    // Afterwards, this worker has to come back without any machine. One of somebody else would look like an old copy.
    let machines = lab.servers.machines(&plan.worker).await?;
    if machines > 0 {
        wrong.push(format!(
            "{} already runs {machines} of somebody's machines, and the fault would hit them. See: vx machine list",
            plan.worker
        ));
    }
    let (pool, host) = (free_in_pool(lab).await?, lab.host.free_bytes().await?);
    if pool < limits.pool_bytes {
        wrong.push(format!("the shared storage has only {} GiB left. See: vx cluster pool", pool >> 30));
    }
    if host < limits.host_bytes {
        wrong.push(format!("the host's disk has only {} GiB left. See: df -h", host >> 30));
    }
    Ok(())
}

/// What virtax would still hand out. It keeps a reserve, and stops before that is touched.
async fn free_in_pool(lab: &Lab) -> Result<u64> {
    #[derive(Deserialize)]
    struct Pool {
        reserve: u64,
        volumes: Vec<Volume>,
    }
    #[derive(Deserialize)]
    struct Volume {
        size: u64,
        used: u64,
    }
    let pool: Pool = lab.vx.ask(&["cluster", "pool"]).await?;
    let free: u64 = pool.volumes.iter().map(|volume| volume.size.saturating_sub(volume.used)).sum();
    Ok(free.saturating_sub(pool.reserve))
}
