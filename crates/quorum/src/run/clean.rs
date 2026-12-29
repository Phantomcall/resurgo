//! Removes what a run made, and nothing else. It goes by names and labels, so it can also clean up after a Quorum that
//! was killed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::limits::Limits;
use super::plan::Plan;
use super::service::MACHINE;
use super::wait::until;
use super::worker;
use crate::lab::{Lab, other_worker};

/// Lifeline puts this on the disks that it copies for a recovery, with the recovery's id.
const RECOVERY: &str = "resurgo/recovery";
/// What a run makes, and the word for removing it. They go in this order: a port leads to a machine, and a machine needs
/// the rest.
pub(super) const KINDS: [(&str, &str); 5] =
    [("port", "release"), ("machine", "remove"), ("point", "remove"), ("disk", "remove"), ("network", "remove")];
/// For one command.
const LIMIT: Duration = Duration::from_secs(20);

/// Anything that virtax has.
#[derive(Deserialize)]
pub(super) struct Thing {
    id: String,
    name: Option<String>,
    #[serde(default)]
    labels: BTreeMap<String, String>,
}

impl Thing {
    /// Its own name, and that of the machine that it is a snapshot of. In our things, that is the run's name.
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.name.iter().chain(self.labels.get(MACHINE)).map(String::as_str)
    }
}

/// `notes` is where each run has a folder for Lifeline's notes. This run's folder goes too.
pub async fn up(lab: &Lab, plan: &Plan, notes: &Path, limits: &Limits) -> Result<()> {
    // A machine on a worker that is off can't be removed. And the next run needs both workers. In a harder case, both can
    // be off.
    let (old, new) = tokio::join!(
        worker::bring_back(lab, &plan.worker, limits.worker),
        worker::bring_back(lab, other_worker(&plan.worker), limits.worker)
    );
    let notes = notes.join(&plan.run);
    let recoveries = recoveries(&notes)?;
    until("everything to be gone", limits.cleaning, async || sweep(lab, &plan.run, &recoveries).await).await?;
    if notes.exists() {
        fs::remove_dir_all(&notes).with_context(|| format!("cannot remove {}", notes.display()))?;
    }
    old.and(new)
}

/// The ids of the recoveries that Lifeline has notes about.
fn recoveries(notes: &Path) -> Result<BTreeSet<String>> {
    let dir = notes.join("recoveries");
    if !dir.exists() {
        return Ok(BTreeSet::new());
    }
    let files = fs::read_dir(&dir).with_context(|| format!("cannot read {}", dir.display()))?;
    let name = |file: std::io::Result<fs::DirEntry>| Some(file.ok()?.path().file_stem()?.to_str()?.to_owned());
    Ok(files.filter_map(name).collect())
}

/// Tries to remove everything of the run once. `Some` if there was nothing left to remove.
///
/// Much of this can fail the first time, such as removing a machine that is still stopping. What fails is still there
/// the next time, so nothing has to be remembered.
async fn sweep(lab: &Lab, run: &str, recoveries: &BTreeSet<String>) -> Result<Option<()>> {
    let vx = &lab.vx;
    let named = |thing: &Thing| thing.name.as_deref() == Some(run);
    let snapshot = |thing: &Thing| thing.labels.get(MACHINE).is_some_and(|machine| machine == run);
    let copied = |thing: &Thing| thing.labels.get(RECOVERY).is_some_and(|recovery| recoveries.contains(recovery));
    let mut clean = true;
    let mut trouble = None;
    for (kind, remove) in KINDS {
        let things: Vec<Thing> = vx.list(kind).await?;
        for thing in things.iter().filter(|thing| match kind {
            "point" => snapshot(thing),
            "disk" => named(thing) || copied(thing),
            _ => named(thing),
        }) {
            clean = false;
            let mut words = vec![kind, remove, &thing.id];
            if kind == "machine" {
                // It says no if the machine isn't running. Whether it can be removed is what counts.
                let _ = vx.tell(LIMIT, &["machine", "stop", &thing.id, "--force"]).await;
                words.extend(["--disks", "all"]);
            }
            trouble = vx.tell(LIMIT, &words).await.err().or(trouble);
        }
    }
    match trouble {
        Some(error) => Err(error),
        None => Ok(clean.then_some(())),
    }
}
