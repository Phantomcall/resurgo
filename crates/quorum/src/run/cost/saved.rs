//! Finds the saved measurements again, so that anyone can show them without a cluster.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::figures::Figures;
use crate::keep::Folder;

/// All that came to their end, the oldest first. Those of another version of Resurgo than the newest one are left out,
/// because they would mix two things.
pub fn saved(root: &Path) -> Result<Vec<Figures>> {
    let mut all = Vec::new();
    for run in Folder::costs(root)? {
        let folder = Folder::open(root, &run)?;
        let Some(text) = folder.read(Folder::COST)? else { continue };
        let cannot = || format!("cannot read {}", folder.path(Folder::COST).display());
        let figures: Figures = serde_json::from_str(&text).with_context(cannot)?;
        ensure!(figures.measurement.run == run, "{}: it belongs to {}", cannot(), figures.measurement.run);
        all.push(figures);
    }
    let newest = all.last().map(|figures| figures.measurement.commit.clone());
    all.retain(|figures| Some(&figures.measurement.commit) == newest.as_ref());
    Ok(all)
}

impl Folder {
    /// The names of the saved measurements, the oldest first.
    fn costs(root: &Path) -> Result<Vec<String>> {
        let place = root.join(Self::COSTS);
        if !place.exists() {
            return Ok(Vec::new());
        }
        let cannot = || format!("cannot read {}", place.display());
        let entries = fs::read_dir(&place).with_context(cannot)?;
        let names = entries.map(|entry| Ok(entry.with_context(cannot)?.file_name().to_string_lossy().into_owned()));
        let mut names: Vec<_> = names.collect::<Result<_>>()?;
        // Beside them are a README and a list of files that git leaves out.
        names.retain(|name| name.starts_with("r-"));
        names.sort_unstable();
        Ok(names)
    }
}
