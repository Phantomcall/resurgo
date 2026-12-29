//! Does the second damage of a harder case, and makes sure that it hit the middle of the recovery.

use std::time::Duration;

use anyhow::{Error, Result, anyhow, bail, ensure};
use tokio::time::{Instant, sleep};

use super::harder::{Event, Second};
use super::plan::{Fault, Plan};
use super::{Quorum, say, worker};
use crate::lab::{State, other_worker};
use crate::time::now_ns;
use crate::watch::suspicion::{self, Suspicion};
use crate::watch::{Lifeline, Recovery};

/// Between two looks at what Lifeline says. Its shortest step takes 300 milliseconds.
const LOOK: Duration = Duration::from_millis(5);

/// When it happened, on the host's clock.
pub struct Done {
    /// Just after it was certain.
    pub at_ns: u64,
    /// When the new worker's power was certainly off, if that was it. Then this is when the last earlier copy ended.
    pub power_off_ns: Option<u64>,
}

/// `None` if its moment never came, because Lifeline didn't get that far. An error if it came too late: then the run
/// proves nothing about it.
pub async fn cause(quorum: &Quorum, plan: &Plan, second: &Second, lifeline: &mut Lifeline) -> Result<Option<Done>> {
    if !moment(quorum, plan, second, lifeline).await? {
        say("Lifeline didn't get far enough for the second event, so that didn't happen");
        return Ok(None);
    }
    sleep(Duration::from_millis(second.after_ms)).await;
    let done = match second.event {
        Event::LifelineDies => lifeline_dies(quorum, plan, lifeline).await?,
        Event::NewWorkerDies => new_worker_dies(quorum, plan, lifeline).await?,
        Event::OldWorkerReturns => old_worker_returns(quorum, plan).await?,
    };
    Ok(Some(done))
}

/// Waits for it. `false` if it never came.
async fn moment(quorum: &Quorum, plan: &Plan, second: &Second, lifeline: &Lifeline) -> Result<bool> {
    let end = Instant::now() + quorum.limits.recovery;
    loop {
        let has_come = match second.once.step() {
            None => suspicion::last(&lifeline.log()?, &plan.worker) == Some(Suspicion::Raised),
            Some(step) => {
                let recovery = lifeline.recovery(&plan.run)?;
                recovery.is_some_and(|recovery| recovery.result != "failed" && recovery.has_begun(step))
            }
        };
        if has_come || Instant::now() >= end {
            return Ok(has_come);
        }
        sleep(LOOK).await;
    }
}

async fn lifeline_dies(quorum: &Quorum, plan: &Plan, lifeline: &mut Lifeline) -> Result<Done> {
    let Quorum { lab, limits, .. } = quorum;
    lifeline.kill().await?;
    let at_ns = now_ns();
    // Nobody writes in its record now, so this is how far it had come.
    let step = still_going(lifeline, plan)?;
    say(&format!("Lifeline is killed while it is {step}. It starts again in {} s", limits.away.as_secs_f32()));
    sleep(limits.away).await;
    lifeline.start_again(lab)?;
    Ok(Done { at_ns, power_off_ns: None })
}

async fn new_worker_dies(quorum: &Quorum, plan: &Plan, lifeline: &Lifeline) -> Result<Done> {
    let Quorum { lab, limits, .. } = quorum;
    let new = other_worker(&plan.worker);
    lab.power.off(new).await?;
    let at_ns = now_ns();
    let step = still_going(lifeline, plan)?;
    say(&format!("{new} is off too, while Lifeline is {step}. Now no worker is left"));
    sleep(limits.nobody).await;
    say(&format!("somebody turns {} on again", plan.worker));
    worker::bring_back(lab, &plan.worker, limits.worker).await?;
    Ok(Done { at_ns, power_off_ns: Some(at_ns) })
}

async fn old_worker_returns(quorum: &Quorum, plan: &Plan) -> Result<Done> {
    let Quorum { lab, .. } = quorum;
    let back = match plan.fault {
        Fault::Network => lab.link.connect(&plan.worker).await,
        Fault::Pause => lab.pause.end(&plan.worker).await,
        Fault::Power => bail!("a worker whose power was cut can't come back in time"),
    };
    let at_ns = now_ns();
    // A worker that is off can't do either, so this comes before that error.
    if lab.power.status(&plan.worker).await? != State::On {
        return Err(too_late(&format!("Lifeline had cut the power of {} already", plan.worker)));
    }
    back?;
    say(&format!("{} is back, and its power was not cut yet", plan.worker));
    Ok(Done { at_ns, power_off_ns: None })
}

/// The step that the recovery is in. An error if it is over.
fn still_going(lifeline: &Lifeline, plan: &Plan) -> Result<String> {
    let recovery = lifeline.recovery(&plan.run)?;
    let step =
        recovery.filter(|recovery| recovery.result == "running").and_then(|recovery| recovery.steps.last().cloned());
    step.map(|step| step.step).ok_or_else(|| too_late("the recovery was over already"))
}

fn too_late(why: &str) -> Error {
    anyhow!(
        "the second event came too late: {why}. So this run proves nothing about it\nNext: try again with another --seed"
    )
}

/// If the recovery got done without it, the run is an ordinary one, and must not pass for a harder one.
pub fn ensure_it_happened(happened: bool, recovery: Option<&Recovery>) -> Result<()> {
    let done = recovery.is_some_and(|recovery| recovery.result == "done");
    ensure!(happened || !done, too_late("the recovery was done without it"));
    Ok(())
}
