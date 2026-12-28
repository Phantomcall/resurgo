//! Keeps the writes that go straight to the machine's own address, in the same format as the history.

use std::fs::File;
use std::io::Write;
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result};

use super::plan::Plan;
use super::wait::until;
use crate::history::{self, Answer, Totals};
use crate::lab::Lab;

/// For reaching ctl-0, if the first tries fail.
const LIMIT: Duration = Duration::from_secs(20);

pub struct Direct<'a> {
    lab: &'a Lab,
    plan: &'a Plan,
    machine: SocketAddr,
    out: File,
    seq: u64,
    pub counted: Totals,
}

impl<'a> Direct<'a> {
    pub fn new(lab: &'a Lab, plan: &'a Plan, machine: SocketAddr, out: File) -> Self {
        Self { lab, plan, machine, out, seq: 0, counted: Totals::default() }
    }

    /// Sends the next write, and saves what was said to it. An error means that nothing is known to have been sent.
    pub async fn write(&mut self) -> Result<Answer> {
        self.seq += 1;
        let (client, bytes) = (format!("{}-direct", self.plan.run), self.plan.load.value_bytes);
        let call = until("ctl-0 to send a write", LIMIT, async || {
            self.lab.servers.write(self.machine, &client, self.seq, bytes).await.map(Some)
        })
        .await?;
        writeln!(self.out, "{}", history::line(&call, &self.plan.run)).context("cannot save a direct write")?;
        self.counted.add(call.answer);
        Ok(call.answer)
    }
}
