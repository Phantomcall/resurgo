//! How long each part of a run may take, and how much space it needs. A run always ends.

use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// For making the machine, until its service answers.
    pub service: Duration,
    /// For Lifeline's first snapshot.
    pub snapshot: Duration,
    /// For the recovery, from the fault on. It is longer than the 30 seconds of promise 4, so that a late one is seen.
    pub recovery: Duration,
    /// How long a Lifeline that was killed is away. Whatever starts it again needs about that.
    pub away: Duration,
    /// How long both workers are off, before somebody turns one on.
    pub nobody: Duration,
    /// How long the new copy is watched before the old worker is turned on again.
    pub settle: Duration,
    /// For the old worker to start, until virtax calls it healthy.
    pub worker: Duration,
    /// How long virtax then gets to start a machine on it, which it must not do.
    pub returned: Duration,
    /// For reading the service's log at the end.
    pub log: Duration,
    /// For Lifeline to stop when it is asked to. It needs less than a second.
    pub stopping: Duration,
    /// For removing what the run made.
    pub cleaning: Duration,
    /// What has to be free on the host's own disk. It never gets this space back from the cluster.
    pub host_bytes: u64,
    /// What has to be free in the shared storage. When that is full, machines freeze.
    pub pool_bytes: u64,
    /// The same for strict mode, which can fill about 16 GiB of it a minute when the clients never pause.
    pub strict_pool_bytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            service: Duration::from_secs(120),
            snapshot: Duration::from_secs(60),
            recovery: Duration::from_secs(60),
            away: Duration::from_secs(1),
            nobody: Duration::from_secs(5),
            settle: Duration::from_secs(5),
            worker: Duration::from_secs(180),
            returned: Duration::from_secs(10),
            log: Duration::from_secs(20),
            stopping: Duration::from_secs(10),
            cleaning: Duration::from_secs(60),
            host_bytes: 10 << 30,
            pool_bytes: 20 << 30,
            strict_pool_bytes: 80 << 30,
        }
    }
}
