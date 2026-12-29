//! What goes on during a run, beside the fault itself. Each part is started, works by itself, and is stopped.

mod host;
mod lifeline;
mod live;
mod load;
mod power_off;
mod probe;
mod program;
mod proxy;
mod snapshots;
pub mod suspicion;

pub use lifeline::{Lifeline, Recovery};
pub use power_off::Seen;
pub use proxy::{Proxy, ProxyPlace};

use std::fs::File;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::history::Totals;
use crate::keep::{Folder, Snapshot};
use crate::lab::{Power, Vx};
use crate::run::plan::Plan;

/// Work that goes on until it is stopped, and then says how much it did. If this is dropped, the work stops too.
pub struct Watch<T> {
    stop: watch::Sender<bool>,
    work: JoinHandle<Result<T>>,
}

impl<T: Send + 'static> Watch<T> {
    fn start<W>(work: impl FnOnce(Stop) -> W) -> Self
    where
        W: Future<Output = Result<T>> + Send + 'static,
    {
        let (stop, stopped) = watch::channel(false);
        Self { stop, work: tokio::spawn(work(Stop(stopped))) }
    }

    /// Whether it broke off by itself, which it never should.
    pub fn broke_off(&self) -> bool {
        self.work.is_finished()
    }

    /// Lets it finish what it is doing. Everything is in its file when this is done.
    pub async fn stop(self) -> Result<T> {
        // Nobody listens any more if it broke off. Then its own error says why.
        let _ = self.stop.send(true);
        self.work.await.context("it crashed")?
    }
}

/// Tells the work when to stop.
struct Stop(watch::Receiver<bool>);

impl Stop {
    async fn asked(&mut self) {
        // An error means that the other side is gone, and then nobody needs the work any more.
        let _ = self.0.wait_for(|stop| *stop).await;
    }
}

/// Starts the load clients. They write to `target`, such as 10.77.0.100:30001, and say what they counted themselves.
pub fn load(plan: &Plan, target: &str, history: File) -> Watch<Totals> {
    let plan = load::plan(plan, target);
    Watch::start(|stop| load::write(plan, history, stop))
}

/// Starts the probe. It says how many requests it made.
pub fn probe(service: &str, out: File) -> Result<Watch<u64>> {
    let memory = format!("http://{service}/memory").parse().with_context(|| format!("{service} is not an address"))?;
    Ok(Watch::start(|stop| probe::ask(memory, out, stop)))
}

/// Starts to record how busy the host is.
pub fn host(out: File) -> Watch<()> {
    Watch::start(|stop| host::record(out, stop))
}

/// Starts to note when each snapshot with this label was made.
pub fn snapshots(vx: &Vx, label: String) -> Watch<Vec<Snapshot>> {
    let vx = vx.clone();
    Watch::start(|stop| snapshots::note(vx, label, stop))
}

/// Starts to look whether this worker is off, and says until when it ran on, and when it was off.
pub fn power_off(power: &Power, worker: &str) -> Watch<Seen> {
    let (power, worker) = (power.clone(), worker.to_owned());
    Watch::start(|stop| power_off::note(power, worker, stop))
}

/// Starts to show what the clients and the probe see. `fault` is how long it still takes until the fault.
pub fn live(folder: &Folder, fault: Duration) -> Result<Watch<()>> {
    let open = |file| File::open(folder.path(file)).with_context(|| format!("cannot read {file}"));
    let (history, probe) = (open(Folder::HISTORY)?, open(Folder::PROBE)?);
    Ok(Watch::start(|stop| live::show(history, probe, fault, stop)))
}
