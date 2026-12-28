//! Saves a run, and finds it again. Everything about it is in `results/<run>/`, so it can be judged at any time, by
//! anyone, without a cluster.

mod folder;
mod load;
mod moments;
mod summary;

pub use folder::Folder;
pub use load::{Saved, load};
pub use moments::{Clock, Counted, Moments, Snapshot};

use anyhow::Result;

use crate::judge::{Judgement, judge};

/// Judges a saved run from its files alone, and saves the outcome beside them. A run whose files are damaged gets no
/// outcome.
pub fn conclude(folder: &Folder) -> Result<Judgement> {
    let saved = load(folder)?;
    let judged = judge(&saved.evidence);
    summary::save(folder, &saved, &judged)?;
    Ok(judged)
}
