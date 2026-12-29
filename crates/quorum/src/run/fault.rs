//! Does the damage.

use anyhow::Result;

use super::plan::Fault;
use crate::lab::Lab;
use crate::time::now_ns;

/// When it happened, on the host's clock.
pub struct Done {
    /// Just before the damage began. So nothing that came after it can count as before it.
    pub began_ns: u64,
    /// When the worker's power was certainly off, if the fault did that. If not, Lifeline has to.
    pub power_off_ns: Option<u64>,
}

/// An error if the damage isn't certain. Then the run would prove nothing.
pub async fn cause(lab: &Lab, fault: Fault, worker: &str) -> Result<Done> {
    let began_ns = now_ns();
    match fault {
        Fault::Power => lab.power.off(worker).await?,
        Fault::Network => lab.link.cut(worker).await?,
        Fault::Pause => lab.pause.begin(worker).await?,
    }
    Ok(Done { began_ns, power_off_ns: (fault == Fault::Power).then(now_ns) })
}

/// What is true afterwards, for the person at the terminal.
pub fn about(fault: Fault, worker: &str) -> String {
    match fault {
        Fault::Power => format!("{worker} is off. Now Lifeline is alone"),
        Fault::Network => format!("{worker} is cut off from the network, and runs on. Now Lifeline is alone"),
        Fault::Pause => {
            format!("virtax's worker program is frozen on {worker}. Its machine runs on. Now Lifeline is alone")
        }
    }
}
