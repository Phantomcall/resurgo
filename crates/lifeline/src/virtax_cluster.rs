//! [`Cluster`] on the virtax SDK.

use std::time::{Duration, SystemTime};

use tokio_stream::StreamExt;
use virtax::{
    Block, Client, Conflict, Device, DiskState, Error, Health, Member, Membership, Overcommit, Placement, PortProtocol,
    Read, Target, TunnelTo, Unavailable,
};

use crate::cluster::*;
use crate::watch::ANSWERS;

/// A new random id for every boot of a Linux kernel.
const BOOT_ID: &str = "/proc/sys/kernel/random/boot_id";

/// Virtax is installed over it, so firewalls let it through.
const SSH: u16 = 22;

/// The client, and the port that Lifeline asks the servers on.
pub struct Virtax(Client, u16);

impl Virtax {
    /// Connects with `VIRTAX_API` and `VIRTAX_API_KEY`.
    pub async fn connect(watch_port: u16) -> Result<Self, Error> {
        Client::from_env().await.map(|client| Self(client, watch_port))
    }
}

fn failure(error: Error) -> Failure {
    let why = error.to_string();
    match error {
        Error::Missing(_) => Failure::Gone,
        Error::Unavailable(Unavailable::NotInApi | Unavailable::NotBuilt { .. }) => Failure::Refused(why),
        Error::Unavailable(Unavailable::NoLeader) | Error::Transport(_) => Failure::Unreachable(why),
        Error::Unavailable(_) => Failure::Later(why),
        Error::Conflict(
            Conflict::WrongPhase { .. }
            | Conflict::NotReady { .. }
            | Conflict::DiskInUse { .. }
            | Conflict::DiskHeld { .. }
            | Conflict::DiskNotLetGo { .. }
            | Conflict::AddressTaken { .. },
        ) => Failure::Later(why),
        _ => Failure::Refused(why),
    }
}

fn gone_is_fine<T>(answer: Result<T, Error>) -> Answer<()> {
    match answer.map_err(failure) {
        Ok(_) | Err(Failure::Gone) => Ok(()),
        Err(other) => Err(other),
    }
}

fn machine(from: virtax::Machine) -> Machine {
    Machine {
        id: from.id.to_string(),
        name: from.name,
        labels: from.labels,
        tags: from.tags,
        worker: from.on.map(|worker| worker.to_string()),
        phase: match from.phase {
            virtax::Phase::Running => Phase::Running,
            virtax::Phase::Paused => Phase::Paused,
            virtax::Phase::Hibernated => Phase::Hibernated,
            _ => Phase::Stopped,
        },
        nets: from.shape.nets().map(|net| Net { name: net.name.clone(), names: net.names.clone() }).collect(),
        memory: from.shape.memory.get(),
        called_off: from.called_off.map(|off| off.why),
    }
}

fn point(from: virtax::Point) -> Point {
    let state = match (from.state, from.doubtful) {
        (virtax::PointState::Failed { why }, _) | (_, Some(why)) => PointState::Failed(why),
        (virtax::PointState::Ready, None) => PointState::Ready,
        (virtax::PointState::Keeping, None) => PointState::Keeping,
    };
    Point {
        id: from.id.to_string(),
        machine: from.labels.get(MACHINE).cloned().unwrap_or_default(),
        of: from.of.to_string(),
        snapshot: from.labels.get(SNAPSHOT).and_then(|number| number.parse().ok()),
        made: from.made.unwrap_or(SystemTime::UNIX_EPOCH),
        state,
        disks: from.disks.into_iter().map(|disk| (disk.name, disk.disk.to_string())).collect(),
        memory: from.shape.memory.get(),
    }
}

fn worker(from: virtax::Worker) -> Worker {
    let given = from.memory_given.unwrap_or_default().get();
    let room = from.memory_total.map(|total| {
        let limit = match from.overcommit {
            Some(Overcommit::Disabled) => total.get(),
            Some(Overcommit::Times(times)) => (total.get() as f64 * times) as u64,
            _ => total.get().saturating_mul(2),
        };
        limit.saturating_sub(given)
    });
    Worker {
        name: from.name.to_string(),
        address: Some(from.at).filter(|at| !at.is_empty()),
        alive: from.health == Health::Alive,
        certain: false,
        open: from.membership == Membership::Serving && from.placement == Placement::Included,
        room,
    }
}

async fn answers(address: &str, port: u16) -> bool {
    // A server that is there refuses at once if nothing listens on this port. That is an answer too.
    let asked = tokio::net::TcpStream::connect((address, port));
    match tokio::time::timeout(ANSWERS, asked).await {
        Ok(Ok(_)) => true,
        Ok(Err(error)) => error.kind() == std::io::ErrorKind::ConnectionRefused,
        Err(_) => false,
    }
}

impl Cluster for Virtax {
    async fn workers(&self) -> Answer<Vec<Worker>> {
        let nodes = self.0.nodes().await.map_err(failure)?;
        let workers = nodes.members.into_iter().filter_map(|member| match member {
            Member::Worker(one) => Some(worker(*one)),
            _ => None,
        });
        Ok(workers.collect())
    }

    async fn answers(&self, address: &str) -> bool {
        answers(address, self.1).await
    }

    async fn answers_elsewhere(&self, address: &str) -> bool {
        answers(address, SSH).await
    }

    async fn machines(&self) -> Answer<Vec<Machine>> {
        let all = self.0.machines().list().await.map_err(failure)?;
        Ok(all.into_iter().map(machine).collect())
    }

    async fn machine(&self, id: &str) -> Answer<Machine> {
        self.0.machine(id).get().await.map(machine).map_err(failure)
    }

    async fn points(&self, machine: &str) -> Answer<Vec<Point>> {
        let all = self.0.points().list().label(MACHINE, machine).await.map_err(failure)?;
        Ok(all.into_iter().map(point).collect())
    }

    async fn capture(&self, machine: &Machine, snapshot: Option<u64>) -> Answer<String> {
        // The label says which machine it is. In the name, a long one could go over virtax's limit.
        let mut taking = self.0.machine(machine.id.as_str()).capture().name("resurgo").label(MACHINE, &machine.name);
        if let Some(number) = snapshot {
            taking = taking.label(SNAPSHOT, number.to_string());
        }
        taking.await.map(|point| point.id.to_string()).map_err(failure)
    }

    async fn point_ready(&self, id: &str) -> Answer<SystemTime> {
        let point = point(self.0.point(id).ready().await.map_err(failure)?);
        match point.state {
            PointState::Ready => Ok(point.made),
            PointState::Keeping => Err(Failure::Later("the point is still being kept".into())),
            PointState::Failed(why) => Err(Failure::Refused(why)),
        }
    }

    async fn remove_point(&self, point: &str) -> Answer<()> {
        gone_is_fine(self.0.point(point).remove().await)
    }

    async fn ports(&self, machine: &str) -> Answer<Vec<Port>> {
        let all = self.0.ports().list().machine(machine).await.map_err(failure)?;
        let ports = all.into_iter().filter_map(|port| {
            let to = port.to?;
            let tcp = port.protocol == PortProtocol::Tcp;
            Some(Port { id: port.id.to_string(), net: to.net, port: to.port, tcp })
        });
        Ok(ports.collect())
    }

    async fn copies(&self, recovery: &str) -> Answer<Vec<(String, String)>> {
        let all = self.0.disks().list().label(RECOVERY, recovery).await.map_err(failure)?;
        let copies = all.into_iter().filter(|disk| !matches!(disk.state, DiskState::Failed { .. }));
        Ok(copies.filter_map(|disk| Some((disk.labels.get(COPY_OF)?.clone(), disk.id.to_string()))).collect())
    }

    async fn copy_disk(&self, disk: &str, recovery: &str) -> Answer<String> {
        let copy = self.0.disk(disk).copy().name(recovery).label(RECOVERY, recovery).label(COPY_OF, disk);
        copy.await.map(|disk| disk.id.to_string()).map_err(failure)
    }

    async fn disk_ready(&self, disk: &str) -> Answer<()> {
        match self.0.disk(disk).ready().await.map_err(failure)?.state {
            DiskState::Ready => Ok(()),
            DiskState::Making { .. } => Err(Failure::Later("the disk is still being made".into())),
            DiskState::Failed { why } => Err(Failure::Refused(why)),
        }
    }

    async fn remove_disk(&self, disk: &str) -> Answer<()> {
        gone_is_fine(self.0.disk(disk).remove().await)
    }

    async fn restore(&self, restore: Restore) -> Answer<String> {
        // The devices have to line up with the point's by name. Mounts, networks and egress rules come from it too.
        let point = self.0.point(restore.point.as_str()).get().await.map_err(failure)?;
        let disk = |name: &str| {
            let found = restore.disks.iter().find(|(block, _)| block == name).map(|(_, disk)| disk.as_str());
            found.ok_or_else(|| Failure::Refused(format!("the point has no disk for the block {name}")))
        };
        let mut new = self.0.machines().create_from_point(&point.id, disk("boot")?);
        for device in &point.shape.devices {
            new = match device {
                Device::Block(block) if block.is_boot() => new,
                Device::Block(block) => {
                    let mut copy = Block::new(&block.name, disk(&block.name)?);
                    copy.mount_at = block.mount_at.clone();
                    new.block(copy)
                }
                // The names move in the rerouting step.
                Device::Net(net) => new.net(virtax::Net::new(&net.name, &net.network).egress(net.egress.clone())),
            };
        }
        for (key, value) in &restore.labels {
            new = new.label(key, value);
        }
        for tag in &restore.tags {
            new = new.tag(tag);
        }
        let made = new.name(&restore.name).on(restore.worker.as_str()).await.map_err(failure)?;
        Ok(made.id.to_string())
    }

    async fn force_stop(&self, machine: &str) -> Answer<()> {
        let handle = self.0.machine(machine);
        match handle.stop().force().await {
            Err(error @ Error::Conflict(Conflict::WrongPhase { .. })) => {
                let wanted = handle.get().await.map_err(failure)?.wanted;
                if wanted == virtax::Phase::Stopped { Ok(()) } else { Err(failure(error)) }
            }
            answer => answer.map(drop).map_err(failure),
        }
    }

    async fn remove_machine(&self, machine: &str) -> Answer<()> {
        gone_is_fine(self.0.machine(machine).remove().await)
    }

    async fn set_names(&self, machine: &str, net: &Net) -> Answer<()> {
        self.0.machine(machine).names(&net.name, net.names.clone()).await.map(drop).map_err(failure)
    }

    async fn route(&self, port: &Port, machine: &str) -> Answer<()> {
        let to = Target::new(machine, &port.net, port.port);
        self.0.port(port.id.as_str()).point(Some(to)).await.map(drop).map_err(failure)
    }

    async fn listens(&self, machine: &str, port: u16) -> Answer<Option<bool>> {
        // The input never ends, so the machine is the only one that can close the connection.
        let to = TunnelTo::Port { port, address: None };
        let mut back = match self.0.machine(machine).tunnel(to, tokio_stream::pending()).await {
            Ok(back) => back,
            Err(Error::Conflict(Conflict::NoInit { .. })) => return Ok(None),
            Err(Error::Missing(virtax::Missing::NothingListens)) => return Ok(Some(false)),
            Err(error) => return Err(failure(error)),
        };
        match tokio::time::timeout(Duration::from_millis(300), back.next()).await {
            // Open and quiet, or it spoke first: something is there.
            Err(_) | Ok(Some(Ok(_))) => Ok(Some(true)),
            Ok(None) | Ok(Some(Err(Error::Missing(virtax::Missing::NothingListens)))) => Ok(Some(false)),
            Ok(Some(Err(Error::Conflict(Conflict::NoInit { .. })))) => Ok(None),
            Ok(Some(Err(error))) => Err(failure(error)),
        }
    }

    async fn boot(&self, machine: &str) -> Answer<Option<String>> {
        let read = async {
            let mut parts = self.0.machine(machine).fs().read(BOOT_ID, None, None).await?;
            let mut text = Vec::new();
            while let Some(part) = parts.next().await {
                if let Read::Chunk(bytes) = part? {
                    text.extend(bytes);
                }
            }
            Ok(text)
        };
        match read.await {
            Ok(text) if text.is_empty() => Err(Failure::Later("the machine did not say which boot this is".into())),
            Ok(text) => Ok(Some(String::from_utf8_lossy(&text).trim().to_owned())),
            Err(Error::Conflict(Conflict::NoInit { .. }) | Error::Missing(virtax::Missing::NotFound { .. })) => {
                Ok(None)
            }
            Err(error) => Err(failure(error)),
        }
    }
}
