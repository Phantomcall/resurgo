//! Capturing one protected machine again and again, and clearing away what is no longer needed.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::time::{Instant, sleep, sleep_until, timeout};

use crate::cluster::*;
use crate::journal::{Journal, Released};
use crate::power::Power;
use crate::proxy::{Call, Proxy};
use crate::recover::{Context, usable};

/// A point that takes longer than this to become ready is given up.
const READY: Duration = Duration::from_secs(60);
/// A machine whose worker has just booted cannot say anything yet.
const BOOT: Duration = Duration::from_secs(60);
/// Without a new snapshot for this long, someone has to know.
const STALE: Duration = Duration::from_secs(30);
/// After a snapshot that failed, when the next one should start at once.
const PAUSE: Duration = Duration::from_secs(1);
/// A snapshot slows the machine down for a moment, because virtax then has to notice every page that changes. So once a
/// reply waits, the other requests under way get half the time of a snapshot to finish as well.
const LINGER: u32 = 2;
/// How many more points than are kept to remember the boot of, for those that could not be removed yet.
pub const SPARE: usize = 5;
/// The strict proxy only has to wait for the write that is under way.
const PROXY_ANSWERS: Duration = Duration::from_secs(5);

/// The machine started again without its memory. Its last good point is kept.
pub struct Restarted {
    pub machine: Machine,
    pub point: String,
}

/// Runs until it is aborted, or until the machine has restarted. One at a time: the next capture starts only once the last point is ready or given up.
/// With `strict`, a proxy sees to it that none of this machine's confirmed writes is lost.
pub async fn protect<C: Cluster, P: Power>(context: Arc<Context<C, P>>, machine: Machine, strict: bool) -> Restarted {
    let every = context.config.snapshot_every;
    let mut strict = context.proxy.as_deref().filter(|_| strict).map(|proxy| Strict::new(proxy, &machine.name));
    tracing::info!(machine = machine.name, id = machine.id, ?every, strict = strict.is_some(), "protecting");
    wait_for_the_last(&context.cluster, &machine).await;
    // Linux makes this id when it is first read. The first point must have it too, or a machine started from it makes
    // another one, and looks as if it had restarted.
    let _ = insist("read which boot this is", BOOT, || context.cluster.boot(&machine.id)).await;
    let mut due = Instant::now();
    let mut last_good = Instant::now();
    let mut alerted = false;
    let mut warned = false;
    loop {
        let covered = match &mut strict {
            Some(strict) => strict.starting().await,
            None => None,
        };
        let started = Instant::now();
        let captured = capture(&context.cluster, &machine, covered).await;
        let took = started.elapsed();
        // Before any reply goes out and any older point is removed: if the machine has restarted, those matter now.
        let captured = match captured {
            Ok((point, made)) => match same_boot(&context, &machine, &point, made, &mut warned).await {
                Ok(None) => Ok((point, made)),
                Ok(Some(good)) => return Restarted { machine, point: good },
                Err(failure) => Err(failure),
            },
            Err(failure) => Err(failure),
        };
        let worked = match captured {
            Ok(point) => {
                if let (Some(strict), Some(number)) = (&mut strict, covered) {
                    strict.ready(&context.journal, number, point).await;
                }
                if alerted {
                    tracing::info!(machine = machine.name, "snapshots work again");
                }
                last_good = Instant::now();
                alerted = false;
                true
            }
            Err(failure) => {
                if let (Some(strict), Some(number)) = (&mut strict, covered) {
                    strict.send(Call::Failed(number)).await;
                }
                tracing::warn!(machine = machine.name, "no snapshot: {failure}");
                if !alerted && last_good.elapsed() > STALE {
                    let seconds = last_good.elapsed().as_secs();
                    tracing::error!(machine = machine.name, seconds, "ALERT: no new snapshot for too long: {failure}");
                    alerted = true;
                }
                false
            }
        };
        if let Err(failure) = clear(&context.cluster, &machine.name, context.config.keep_ready).await {
            tracing::warn!(machine = machine.name, "cannot clear old points, trying again later: {failure}");
        }
        if let Some(strict) = &mut strict {
            let next_reply = async {
                strict.waiting().await;
                sleep(took / LINGER).await;
            };
            tokio::select! {
                () = next_reply, if worked => {}
                () = sleep(if worked { every } else { PAUSE }) => {}
            }
            continue;
        }
        if every.is_zero() {
            if !worked {
                sleep(PAUSE).await;
            }
            continue;
        }
        due += every;
        let late = Instant::now().saturating_duration_since(due);
        if !late.is_zero() {
            let skipped = late.as_nanos().div_ceil(every.as_nanos()) as u32;
            tracing::warn!(machine = machine.name, skipped, "snapshots skipped: the last one took too long");
            due += every * skipped;
        }
        sleep_until(due).await;
    }
}

/// Checks that the machine still has the memory it had at its last good point, so that this new one is good too. If it
/// has restarted, answers the last good point, and that is then the newest one.
async fn same_boot<C: Cluster, P: Power>(
    context: &Context<C, P>,
    machine: &Machine,
    point: &str,
    made: SystemTime,
    warned: &mut bool,
) -> Answer<Option<String>> {
    let cluster = &context.cluster;
    let boot = match insist("read which boot this is", BOOT, || cluster.boot(&machine.id)).await {
        Ok(Some(boot)) => boot,
        Ok(None) => {
            if !*warned {
                tracing::warn!(machine = machine.name, "virtax cannot look inside, so a restart will not be noticed");
            }
            *warned = true;
            return Ok(None);
        }
        Err(failure) => {
            // It may be of a machine without its memory, and a recovery would take the newest.
            let _ = insist("remove the point", Duration::from_secs(10), || cluster.remove_point(point)).await;
            return Err(failure);
        }
    };
    if let Some(good) = context.journal.boot(&machine.name).filter(|known| known.machine == machine.id)
        && good.boot != boot
    {
        let all = insist("read the points", FOREVER, || cluster.points(&machine.name)).await?;
        let is_newer = |point: &&Point| point.of == machine.id && point.id != good.point && point.made > good.made;
        for newer in all.iter().filter(is_newer) {
            if let Err(failure) = insist("remove a point", READY, || cluster.remove_point(&newer.id)).await {
                tracing::error!(point = newer.id, "ALERT: this snapshot has no memory in it, and stays: {failure}");
            }
        }
        return Ok(Some(good.point));
    }
    let keep = context.config.keep_ready + SPARE;
    if let Err(error) = context.journal.save_boot(&machine.name, &machine.id, &boot, (point, made), keep) {
        tracing::error!(machine = machine.name, "ALERT: {error:#}");
    }
    Ok(None)
}

/// A Lifeline that ran before may have left a capture unfinished.
async fn wait_for_the_last<C: Cluster>(cluster: &C, machine: &Machine) {
    let points = insist("read the points", READY, || cluster.points(&machine.name)).await.unwrap_or_default();
    for point in points.iter().filter(|point| point.of == machine.id && point.state == PointState::Keeping) {
        let _ = insist("wait for a point", READY, || cluster.point_ready(&point.id)).await;
    }
}

async fn capture<C: Cluster>(cluster: &C, machine: &Machine, snapshot: Option<u64>) -> Answer<(String, SystemTime)> {
    let started = Instant::now();
    let point = timeout(READY, cluster.capture(machine, snapshot))
        .await
        .unwrap_or_else(|_| Err(Failure::Later("the capture got no answer".into())))?;
    let made = match insist("wait for the point", READY, || cluster.point_ready(&point)).await {
        Ok(made) => made,
        Err(failure) => {
            let _ = insist("remove the point", Duration::from_secs(10), || cluster.remove_point(&point)).await;
            return Err(failure);
        }
    };
    let ms = started.elapsed().as_millis() as u64;
    tracing::info!(machine = machine.name, point, ms, "snapshot ready");
    Ok((point, made))
}

/// Telling the strict proxy about each snapshot. When in doubt it is told nothing, and only counts on the next one.
struct Strict<'a> {
    proxy: &'a dyn Proxy,
    machine: &'a str,
    /// Of the last snapshot. It starts from the clock, so a Lifeline that was restarted repeats none.
    number: u64,
    /// Whether the proxy has dropped what an earlier copy of the machine may have left behind.
    dropped: bool,
    silent: bool,
}

impl<'a> Strict<'a> {
    fn new(proxy: &'a dyn Proxy, machine: &'a str) -> Self {
        let clock = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        Self { proxy, machine, number: clock.as_millis() as u64, dropped: false, silent: false }
    }

    /// Answers the next snapshot's number once the proxy knows what will be in it. None when the proxy does not answer:
    /// it then does not count on that snapshot.
    async fn starting(&mut self) -> Option<u64> {
        if !self.dropped {
            self.send(Call::Recovered).await?;
            self.dropped = true;
        }
        self.number += 1;
        self.send(Call::Starting(self.number)).await?;
        Some(self.number)
    }

    /// The point is in shared storage, so its replies may go out. From then on, no older point may be restored.
    async fn ready(&mut self, journal: &Journal, number: u64, (point, made): (String, SystemTime)) {
        match journal.release(self.machine, Released { point, made }) {
            Ok(()) => drop(self.send(Call::Ready(number)).await),
            Err(error) => tracing::error!(machine = self.machine, "ALERT: no reply is released: {error:#}"),
        }
    }

    /// Answers once a reply is held, and never when the proxy cannot say.
    async fn waiting(&self) {
        if self.proxy.send(Call::Waiting).await.is_err() {
            std::future::pending().await
        }
    }

    async fn send(&mut self, call: Call) -> Option<()> {
        let answer = timeout(PROXY_ANSWERS, self.proxy.send(call)).await;
        match answer.unwrap_or_else(|_| Err("no answer in time".to_owned())) {
            Ok(_) => {
                if self.silent {
                    tracing::info!(machine = self.machine, "the strict proxy answers again");
                }
                self.silent = false;
                Some(())
            }
            Err(why) => {
                if !self.silent {
                    tracing::error!(
                        machine = self.machine,
                        "ALERT: the strict proxy does not answer, so clients may have to wait: {why}"
                    );
                }
                self.silent = true;
                None
            }
        }
    }
}

/// Keeps the newest ready points, and the newest that the strict proxy counts on: while the service is down, no new one
/// counts, and without that one there would be nothing to recover from. Removes older ones, failed ones, and ones that
/// never became ready.
pub async fn clear<C: Cluster>(cluster: &C, machine: &str, keep: usize) -> Answer<()> {
    let points = insist("read the points", Duration::from_secs(10), || cluster.points(machine)).await?;
    let ready = usable(points.clone());
    let newest = ready.first().map(|point| point.made);
    let counts = ready.iter().find(|point| point.snapshot.is_some()).map(|point| &point.id);
    let unwanted = points.iter().filter(|point| match point.state {
        PointState::Ready => ready.iter().skip(keep).any(|old| old.id == point.id && counts != Some(&old.id)),
        PointState::Failed(_) => true,
        PointState::Keeping => newest.is_some_and(|newest| point.made < newest),
    });
    for point in unwanted {
        insist("remove a point", Duration::from_secs(10), || cluster.remove_point(&point.id)).await?;
    }
    Ok(())
}
