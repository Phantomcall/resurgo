//! The cluster, as Quorum asks and breaks it: with `vx`, with `scripts/power`, and over SSH. Lifeline is not asked,
//! because it is what is being tested.

mod clock;
pub mod command;
mod direct;
mod host;
mod power;
mod servers;
mod vx;

pub use host::{Host, Other};
pub use power::{Power, State};
pub use servers::Servers;
pub use vx::{Point, Vx, Worker};

use std::path::Path;

use anyhow::Result;

pub struct Lab {
    pub vx: Vx,
    pub power: Power,
    pub servers: Servers,
    pub host: Host,
}

impl Lab {
    /// `root` is the repository's folder, `cluster` is the one that `scripts/build.sh` made, and `vx` is the program.
    pub fn find(root: &Path, cluster: &Path, vx: &Path) -> Result<Self> {
        Ok(Self {
            vx: Vx::new(vx, &cluster.join("virtax/.virtax-state/api-key"))?,
            power: Power::new(&root.join("scripts/power"), cluster)?,
            servers: Servers::new("ssh", &cluster.join("id")),
            host: Host::new(Path::new("/proc"), cluster),
        })
    }
}
