//! Finds the earlier runs that left something in the cluster. It takes up room there, and the next run's Lifeline would
//! look after a machine that was left, too.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

use super::clean::{KINDS, Thing};
use super::name::is_a_runs;
use crate::lab::Lab;

/// The names of these runs. `notes` is where each run has a folder for Lifeline's notes.
pub async fn runs(lab: &Lab, notes: &Path) -> Result<BTreeSet<String>> {
    let mut names = folders(notes)?;
    for (kind, _) in KINDS {
        let things: Vec<Thing> = lab.vx.list(kind).await?;
        names.extend(things.iter().flat_map(Thing::names).map(str::to_owned));
    }
    names.retain(|name| is_a_runs(name));
    Ok(names)
}

/// A run's notes are the last thing that is removed. So they also tell of a disk that Lifeline copied, which has only the
/// recovery's id on it.
fn folders(notes: &Path) -> Result<BTreeSet<String>> {
    if !notes.exists() {
        return Ok(BTreeSet::new());
    }
    let cannot = || format!("cannot read {}", notes.display());
    let entries = fs::read_dir(notes).with_context(cannot)?;
    entries.map(|entry| Ok(entry.with_context(cannot)?.file_name().to_string_lossy().into_owned())).collect()
}
