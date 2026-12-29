//! Counts the copies of the run's machine in the kernels of both workers. A second one is found there wherever it is, and
//! whatever virtax or Lifeline say.

use std::time::Duration;

use anyhow::Result;

use super::wait::until;
use crate::lab::{Lab, WORKERS};

/// How many machines each worker ran before the run made its own.
pub struct Before([u64; WORKERS.len()]);

/// The machines that weren't there before the run.
pub struct Copies([u64; WORKERS.len()]);

impl Before {
    pub async fn count(lab: &Lab, limit: Duration) -> Result<Self> {
        count(lab, limit).await.map(Self)
    }

    pub async fn copies(&self, lab: &Lab, limit: Duration) -> Result<Copies> {
        let now = count(lab, limit).await?;
        Ok(Copies(std::array::from_fn(|worker| now[worker].saturating_sub(self.0[worker]))))
    }
}

impl Copies {
    pub fn on(&self, worker: &str) -> u64 {
        WORKERS.iter().zip(self.0).filter(|(name, _)| **name == worker).map(|(_, copies)| copies).sum()
    }

    pub fn all(&self) -> u64 {
        self.0.iter().sum()
    }
}

async fn count(lab: &Lab, limit: Duration) -> Result<[u64; WORKERS.len()]> {
    let mut machines = [0; WORKERS.len()];
    for (worker, machines) in WORKERS.iter().zip(&mut machines) {
        let ask = async || lab.servers.machines(worker).await.map(Some);
        *machines = until(&format!("{worker}'s kernel to say what it runs"), limit, ask).await?;
    }
    Ok(machines)
}
