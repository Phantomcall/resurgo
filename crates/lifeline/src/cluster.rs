//! What Lifeline needs from virtax, and nothing more, so that recovery can be tested without a cluster.

use std::collections::BTreeMap;
use std::future::Future;
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};
use tokio::time::Instant;

/// A machine with this label set to `true` is protected.
pub const PROTECT: &str = "resurgo/protect";
/// On every point Resurgo takes: the name of the machine it is of. Ids change in a recovery, the name does not.
pub const MACHINE: &str = "resurgo/machine";
/// On a point of a machine in strict mode: the snapshot's number, by which the proxy knows what came after it.
pub const SNAPSHOT: &str = "resurgo/snapshot";
/// On what a recovery makes, so that it is found again instead of made twice after a crash.
pub const RECOVERY: &str = "resurgo/recovery";
/// On a disk copied for a recovery: the frozen disk it came from.
pub const COPY_OF: &str = "resurgo/copy-of";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Running,
    Paused,
    Stopped,
    Hibernated,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Net {
    pub name: String,
    /// The names it is found by on its network.
    pub names: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub id: String,
    pub name: String,
    pub labels: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub worker: Option<String>,
    pub phase: Phase,
    pub nets: Vec<Net>,
    pub memory: u64,
    /// Why its last start was called off.
    pub called_off: Option<String>,
}

impl Machine {
    pub fn is_protected(&self) -> bool {
        self.labels.get(PROTECT).is_some_and(|value| value == "true")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PointState {
    Keeping,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Point {
    pub id: String,
    /// The value of its [`MACHINE`] label.
    pub machine: String,
    /// The id of the machine it was taken of.
    pub of: String,
    /// The value of its [`SNAPSHOT`] label.
    pub snapshot: Option<u64>,
    pub made: SystemTime,
    pub state: PointState,
    /// The name of each block, with its frozen disk.
    pub disks: Vec<(String, String)>,
    pub memory: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worker {
    pub name: String,
    /// Where the server itself answers, if that is known.
    pub address: Option<String>,
    pub alive: bool,
    /// When it is not alive: Lifeline has seen that itself, so there is nothing to wait for.
    pub certain: bool,
    /// Whether new machines may be put on it.
    pub open: bool,
    /// How much more memory its machines may be given. None when it has not said.
    pub room: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Port {
    pub id: String,
    pub net: String,
    pub port: u16,
    pub tcp: bool,
}

/// A machine to start from a point.
#[derive(Clone, Debug)]
pub struct Restore {
    pub point: String,
    /// The name of each block, with the disk it gets.
    pub disks: Vec<(String, String)>,
    pub name: String,
    pub labels: BTreeMap<String, String>,
    pub tags: Vec<String>,
    pub worker: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// What was named is not there.
    Gone,
    /// It may work later. Whether the change was made is not always known.
    Later(String),
    /// The control server gave no answer. Whether the change was made is not known.
    Unreachable(String),
    /// Asking again will not help.
    Refused(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Gone => f.write_str("it is not there"),
            Self::Later(why) | Self::Unreachable(why) | Self::Refused(why) => f.write_str(why),
        }
    }
}

pub type Answer<T> = Result<T, Failure>;

/// Every call may be repeated without harm, except [`Cluster::capture`], [`Cluster::copy_disk`] and
/// [`Cluster::restore`]: what those make carries a label to find it by.
pub trait Cluster: Send + Sync + 'static {
    /// As virtax sees them. What Lifeline sees itself comes on top, see `Context::workers`.
    fn workers(&self) -> impl Future<Output = Answer<Vec<Worker>>> + Send;
    /// Whether the server at this address answers at all, without asking virtax.
    fn answers(&self, address: &str) -> impl Future<Output = bool> + Send;
    /// The same on another port, before a server is called dead: a firewall may only have closed the first one. Not to be
    /// asked often, because an SSH server listens there.
    fn answers_elsewhere(&self, address: &str) -> impl Future<Output = bool> + Send;
    fn machines(&self) -> impl Future<Output = Answer<Vec<Machine>>> + Send;
    fn machine(&self, id: &str) -> impl Future<Output = Answer<Machine>> + Send;
    /// The points Resurgo took of the machine with this name.
    fn points(&self, machine: &str) -> impl Future<Output = Answer<Vec<Point>>> + Send;
    /// Takes a point and answers its id. It is not ready yet. In strict mode it gets that snapshot's number.
    fn capture(&self, machine: &Machine, snapshot: Option<u64>) -> impl Future<Output = Answer<String>> + Send;
    /// Answers when the point was made, once it is ready. Refuses once it has failed.
    fn point_ready(&self, point: &str) -> impl Future<Output = Answer<SystemTime>> + Send;
    fn remove_point(&self, point: &str) -> impl Future<Output = Answer<()>> + Send;
    /// The public ports that lead to this machine.
    fn ports(&self, machine: &str) -> impl Future<Output = Answer<Vec<Port>>> + Send;
    /// The copies made for a recovery: the frozen disk, then its copy.
    fn copies(&self, recovery: &str) -> impl Future<Output = Answer<Vec<(String, String)>>> + Send;
    fn copy_disk(&self, disk: &str, recovery: &str) -> impl Future<Output = Answer<String>> + Send;
    /// Answers once the disk is ready, or refuses once it has failed.
    fn disk_ready(&self, disk: &str) -> impl Future<Output = Answer<()>> + Send;
    fn remove_disk(&self, disk: &str) -> impl Future<Output = Answer<()>> + Send;
    fn restore(&self, restore: Restore) -> impl Future<Output = Answer<String>> + Send;
    /// Works once virtax wants the machine stopped, whether or not its worker has heard of that.
    fn force_stop(&self, machine: &str) -> impl Future<Output = Answer<()>> + Send;
    fn remove_machine(&self, machine: &str) -> impl Future<Output = Answer<()>> + Send;
    fn set_names(&self, machine: &str, net: &Net) -> impl Future<Output = Answer<()>> + Send;
    fn route(&self, port: &Port, machine: &str) -> impl Future<Output = Answer<()>> + Send;
    /// Whether something listens on this port inside the machine. None when that cannot be asked of this machine.
    fn listens(&self, machine: &str, port: u16) -> impl Future<Output = Answer<Option<bool>>> + Send;
    /// What the machine's kernel calls its current boot. It is part of the memory: a restored machine still has it, one
    /// that restarted has another. None when that cannot be asked of this machine.
    fn boot(&self, machine: &str) -> impl Future<Output = Answer<Option<String>>> + Send;
}

/// No limit: what is asked has to be known before anything else can be done.
pub const FOREVER: Duration = Duration::from_secs(365 * 24 * 60 * 60);

/// Asks again until it works, is refused, or the time is up. Time in which virtax cannot be reached does not count,
/// because it says nothing about what was asked. Raises an alert once when it takes long.
pub async fn insist<T, F>(what: &str, limit: Duration, mut ask: impl FnMut() -> F) -> Answer<T>
where
    F: Future<Output = Answer<T>>,
{
    const ATTEMPT: Duration = Duration::from_secs(12);
    const PAUSE: Duration = Duration::from_millis(100);
    const LONG: Duration = Duration::from_secs(30);
    let started = Instant::now();
    let mut end = started + limit;
    let mut alerted = false;
    let mut pause = PAUSE;
    loop {
        let asked = Instant::now();
        let left = end.saturating_duration_since(asked);
        let (why, counts) = match tokio::time::timeout(ATTEMPT.min(left), ask()).await {
            Ok(Err(Failure::Later(why))) => (why, true),
            Ok(Err(Failure::Unreachable(why))) => (why, false),
            Ok(answer) => return answer,
            Err(_) => ("no answer in time".to_owned(), true),
        };
        tokio::time::sleep(pause).await;
        if counts {
            pause = PAUSE;
        } else {
            end += asked.elapsed();
            // A control server that is coming back has enough to do.
            pause = (pause * 2).min(Duration::from_secs(1));
        }
        if Instant::now() >= end {
            return Err(Failure::Later(format!("cannot {what}: {why}")));
        }
        if !alerted && started.elapsed() > LONG {
            tracing::error!("ALERT: still trying to {what}: {why}");
            alerted = true;
        }
    }
}
