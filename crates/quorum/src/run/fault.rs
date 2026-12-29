//! Does the damage.

use anyhow::{Result, bail};

use super::plan::Fault;
use crate::lab::Lab;
use crate::time::now_ns;

/// When it happened, on the host's clock.
pub struct Done {
    /// Just before the damage began. So nothing that came after it can count as before it.
    pub began_ns: u64,
    /// When the worker's power was certainly off.
    pub power_off_ns: u64,
}

/// Whether Quorum can cause this fault. It is asked before anything is made.
pub fn known(fault: Fault) -> Result<()> {
    match fault {
        Fault::Power => Ok(()),
        Fault::Network | Fault::Pause => bail!("Quorum can't cause this fault yet\nNext: use --fault power"),
    }
}

pub async fn cause(lab: &Lab, fault: Fault, worker: &str) -> Result<Done> {
    known(fault)?;
    let began_ns = now_ns();
    lab.power.off(worker).await?;
    Ok(Done { began_ns, power_off_ns: now_ns() })
}
