//! Makes the machine that a run is about, with Jason's demo service in it. Everything gets the run's name, so that it can
//! be found and removed again.

use std::net::SocketAddr;

use anyhow::{Context, Result};
use serde::Deserialize;
use tokio::time::timeout;

use super::limits::Limits;
use super::plan::Plan;
use super::wait::until;
use crate::http::Http;
use crate::lab::Lab;

/// One fixed version, so that runs can be compared.
const IMAGE: &str = "ghcr.io/phantomcall/resurgo-kv-demo:b51e84c871902606fba67b5f2e81bc053b68f095";
/// Where the service listens inside the machine.
const PORT: u16 = 8080;
/// Lifeline protects the machines with this label.
const PROTECT: &str = "resurgo/protect=true";
/// Lifeline puts the machine's name on its snapshots with this one.
pub const MACHINE: &str = "resurgo/machine";

pub struct Service {
    /// Where everybody reaches it, such as 10.77.0.100:30001. It leads to the new copy after a recovery.
    pub public: String,
    /// The machine's own address, which only the cluster's servers reach.
    pub direct: SocketAddr,
}

#[derive(Deserialize)]
struct Made {
    id: String,
}

pub async fn make(lab: &Lab, plan: &Plan, limits: &Limits) -> Result<Service> {
    let making = timeout(limits.service, steps(lab, plan, limits)).await;
    making
        .map_err(|_| anyhow::anyhow!("it took longer than {} s", limits.service.as_secs_f32()))
        .flatten()
        .context("cannot make the machine")
}

async fn steps(lab: &Lab, plan: &Plan, limits: &Limits) -> Result<Service> {
    let (vx, name, limit) = (&lab.vx, plan.run.as_str(), limits.service);
    let range = range(lab).await?;
    let network: Made = vx.ask(&["network", "create", "--name", name]).await?;
    let disk: Made = vx.ask_within(limit, &["disk", "from-image", IMAGE, "--name", name]).await?;
    vx.tell(limit, &["disk", "wait", &disk.id]).await?;
    let net = format!("eth0={}", network.id);
    let size = ["--cpus", "1", "--memory", "512M"];
    let place = ["--on", &plan.worker, "--net", &net, "--label", PROTECT, "--wait"];
    let create = [&["machine", "create", &disk.id, "--name", name][..], &size, &place].concat();
    let machine: Machine = vx.ask_within(limit, &create).await?;
    let to = format!("{}:eth0:{PORT}", machine.id);
    let port: Port = vx.ask(&["port", "allocate", &range, "tcp", "--to", &to, "--name", name]).await?;
    let service = Service { public: format!("{}:{}", port.address, port.port), direct: machine.address()? };
    let (http, memory) = (Http::new(), format!("http://{}/memory", service.public).parse()?);
    until("the service to answer", limit, async || {
        http.get(&memory, std::time::Duration::from_secs(1)).await.map(Some)
    })
    .await?;
    Ok(service)
}

/// The public addresses that virtax may give out.
async fn range(lab: &Lab) -> Result<String> {
    #[derive(Deserialize)]
    struct Range {
        name: String,
        r#use: String,
    }
    let ranges: Vec<Range> = lab.vx.list("range").await?;
    let range = ranges.into_iter().find(|range| range.r#use == "ports");
    Ok(range.context("the cluster has no range of public addresses")?.name)
}

#[derive(Deserialize)]
struct Port {
    address: String,
    port: u16,
}

#[derive(Deserialize)]
struct Machine {
    id: String,
    shape: Shape,
}

#[derive(Deserialize)]
struct Shape {
    devices: Vec<Device>,
}

#[derive(Deserialize)]
struct Device {
    /// Only a network device has one.
    address: Option<String>,
}

impl Machine {
    fn address(&self) -> Result<SocketAddr> {
        let address = self.shape.devices.iter().find_map(|device| device.address.as_deref());
        let address = address.context("virtax gave the machine no address")?;
        format!("{address}:{PORT}").parse().with_context(|| format!("{address:?} is not an address"))
    }
}

/// The label of all snapshots of the run's machine.
pub fn snapshots(plan: &Plan) -> String {
    format!("{MACHINE}={}", plan.run)
}

/// Waits until Lifeline has a snapshot that it could restore. Before that, no recovery is possible.
pub async fn protected(lab: &Lab, plan: &Plan, limits: &Limits) -> Result<()> {
    until("Lifeline's first snapshot", limits.snapshot, async || {
        let points = lab.vx.points(&snapshots(plan)).await?;
        Ok(points.iter().any(|point| point.ready).then_some(()))
    })
    .await
}
