//! The cluster, as Quorum asks and breaks it: with `vx`, with `power`, `link` and `pause` from `scripts/`, and over SSH.
//! Lifeline is not asked, because it is what is being tested.

mod clock;
pub mod command;
mod direct;
mod host;
mod link;
mod pause;
mod power;
mod script;
mod servers;
mod vx;

pub use host::{Host, Other};
pub use link::Link;
pub use pause::Pause;
pub use power::Power;
pub use script::State;
pub use servers::Servers;
pub use vx::{Point, Vx, Worker};

use std::path::Path;

use anyhow::{Result, ensure};

/// The cluster has no more than these two.
pub const WORKERS: [&str; 2] = ["worker-0", "worker-1"];

/// The one that a machine goes to when this worker dies.
pub fn other_worker(worker: &str) -> &'static str {
    if worker == WORKERS[0] { WORKERS[1] } else { WORKERS[0] }
}

pub struct Lab {
    pub vx: Vx,
    pub power: Power,
    pub link: Link,
    pub pause: Pause,
    pub servers: Servers,
    pub host: Host,
}

impl Lab {
    /// `root` is the repository's folder, `cluster` is the one that `scripts/build.sh` made, and `vx` is the program.
    pub fn find(root: &Path, cluster: &Path, vx: &Path) -> Result<Self> {
        ensure!(
            root.join("scripts/power").is_file(),
            "{} is not the repository's folder\nNext: go there, or say where it is with --root",
            root.display()
        );
        let key = cluster.join("virtax/.virtax-state/api-key");
        ensure!(
            key.is_file(),
            "there is no test cluster in {}\nNext: scripts/build.sh builds one. If you have one already, say where it is \
             with --cluster",
            cluster.display()
        );
        ensure!(
            vx.is_file(),
            "virtax's own program is not in {}\nNext: install it the way scripts/steps/install.sh does",
            vx.display()
        );
        Ok(Self {
            vx: Vx::new(vx, &key)?,
            power: Power::new(&root.join("scripts/power"), cluster)?,
            link: Link::new(&root.join("scripts/link"), cluster)?,
            pause: Pause::new(&root.join("scripts/pause"), cluster)?,
            servers: Servers::new("ssh", &cluster.join("id")),
            host: Host::new(Path::new("/proc"), cluster),
        })
    }
}
