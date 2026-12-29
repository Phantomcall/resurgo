//! Looks whether the cluster is fit for a run. A run on a sick cluster says nothing about Resurgo.

use std::net::TcpListener;

use anyhow::{Result, ensure};
use serde::Deserialize;

use super::limits::Limits;
use super::plan::Plan;
use super::{Quorum, earlier};
use crate::lab::{Lab, State};
use crate::watch::ProxyPlace;

/// Everything that is wrong, each with what to do about it.
#[derive(Default)]
struct Wrong(Vec<String>);

impl Wrong {
    fn add(&mut self, what: &str, next: &str) {
        self.0.push(format!("- {what}\n  Next: {next}"));
    }
}

/// Changes nothing. The error has everything that is wrong at once.
pub async fn check(quorum: &Quorum, plan: &Plan) -> Result<()> {
    let Quorum { lab, proxy, notes, limits, .. } = quorum;
    let mut wrong = Wrong::default();
    for other in lab.host.others()? {
        wrong.add(&format!("this is still running, and has to end first: {other}"), &other.next());
    }
    for server in ["ctl-0", "worker-0", "worker-1"] {
        match lab.power.status(server).await? {
            // Nobody ever cuts ctl-0 off or pauses it.
            State::On if server == "ctl-0" => {}
            State::On if !lab.link.is_connected(server).await? => {
                let next = format!("scripts/link up {server}");
                wrong.add(&format!("{server} is not connected to the network"), &next);
            }
            State::On => program(lab, server, &mut wrong).await?,
            State::Off => wrong.add(&format!("{server} is off"), &format!("scripts/power on {server}")),
            State::Unknown => {
                let next = format!("scripts/power status {server}");
                wrong.add(&format!("nobody can tell whether {server} is on"), &next);
            }
        }
    }
    // A server that is off can't answer the rest.
    if wrong.0.is_empty() {
        cluster(lab, plan, limits, &mut wrong).await?;
        for run in earlier::runs(lab, notes).await? {
            let next = format!("target/release/quorum clean {run}");
            wrong.add(&format!("run {run} left something in the cluster"), &next);
        }
        if plan.strict {
            ports(proxy, &mut wrong);
        }
    }
    ensure!(wrong.0.is_empty(), "the cluster isn't ready for a run:\n{}", wrong.0.join("\n"));
    Ok(())
}

/// Virtax can call a worker alive that was only just turned on, before its program there runs.
async fn program(lab: &Lab, worker: &str, wrong: &mut Wrong) -> Result<()> {
    match lab.pause.status(worker).await? {
        State::Off => {}
        State::On => {
            let next = format!("scripts/pause off {worker}");
            wrong.add(&format!("virtax's worker program is frozen on {worker}"), &next);
        }
        State::Unknown => {
            let what = format!("nobody can tell whether virtax's worker program runs on {worker}");
            wrong.add(&what, "try again in a minute. It takes that long after a start");
        }
    }
    Ok(())
}

/// If another program listens there, the clients would write through that one.
fn ports(proxy: &ProxyPlace, wrong: &mut Wrong) {
    for address in [proxy.clients, proxy.control] {
        if let Err(error) = TcpListener::bind(address) {
            let what = format!("the strict proxy can't listen on {address}: {error}");
            wrong
                .add(&what, &format!("stop what listens there. This shows it: ss -ltnp 'sport = :{}'", address.port()));
        }
    }
}

async fn cluster(lab: &Lab, plan: &Plan, limits: &Limits, wrong: &mut Wrong) -> Result<()> {
    for worker in lab.vx.workers().await? {
        if worker.health != "alive" {
            let what = format!("virtax says that {} is {}", worker.name, worker.health);
            wrong.add(&what, "try again in a minute. It takes that long after a start");
        }
    }
    // Afterwards, these have to come back without any machine. One of somebody else would look like an old copy.
    for worker in plan.hits() {
        let machines = lab.servers.machines(worker).await?;
        if machines > 0 {
            let what = format!("{worker} already runs {machines} of somebody's machines, and the fault would hit them");
            wrong.add(&what, "ask whose they are. This shows them: vx machine list");
        }
    }
    let (pool, host) = (free_in_pool(lab).await?, lab.host.free_bytes().await?);
    let needed = if plan.strict { limits.strict_pool_bytes } else { limits.pool_bytes };
    if pool < needed {
        let what = format!("the shared storage has only {} GiB left, and a run needs {}", pool >> 30, needed >> 30);
        wrong.add(
            &what,
            "remove machines, disks and points that nobody needs. This shows how full it is: vx cluster pool",
        );
    }
    if host < limits.host_bytes {
        let what = format!("the host's disk has only {} GiB left", host >> 30);
        wrong.add(&what, "make room. This shows how full it is: df -h");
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
