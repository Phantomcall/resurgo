//! `quorum cost`: measures what snapshots cost (Q7 in the PRD). The same clients write as fast as they can to a machine
//! without Resurgo, to one with it, and to one in strict mode.
//!
//! A measurement has the steps of a run, but nothing is broken, so there is no verdict. It is saved in a folder that the
//! report skips. [`series`] says what is measured, `carry_out` does it, [`figures`] works out the numbers from what was
//! saved, and [`table`] shows them.

mod carry_out;
pub mod figures;
pub mod measurement;
pub mod saved;
pub mod series;
pub mod snapshots;
pub mod table;

use std::pin::pin;

use anyhow::{Context, Result, anyhow};

use super::{Quorum, name, ready, say};
use crate::keep::Folder;
use figures::Figures;
use measurement::Measurement;

pub struct Measured {
    /// An error means that something of ours failed, or that somebody stopped it.
    pub figures: Result<Figures>,
    /// What went wrong with cleaning up, and what to do about it.
    pub left: Option<String>,
}

impl Quorum {
    /// Makes all measurements of this many rounds, one after the other. The first that fails ends it. What was measured
    /// before stays saved.
    pub async fn cost(&self, rounds: u32, commit: &str, stop: impl Future<Output = ()>) -> Result<Option<String>> {
        let mut stop = pin!(stop);
        let series = series::series(rounds);
        for (number, one) in (1..).zip(&series) {
            let measurement = Measurement::new(name::new(), *one, commit.into());
            say(&format!("{number} of {}: {}", series.len(), measurement.about()));
            let Measured { figures, left } = self.measure(&measurement, stop.as_mut()).await?;
            match figures {
                Ok(figures) => say(&figures.about()),
                // Both have to be heard of, and the second one says what to do first.
                Err(error) if left.is_some() => say(&format!("{error:#}")),
                Err(error) => return Err(error),
            }
            if left.is_some() {
                return Ok(left);
            }
        }
        Ok(None)
    }

    /// Makes one. When `stop` is done, it breaks off.
    ///
    /// An error means that it didn't begin, and that nothing in the cluster was touched.
    pub async fn measure(&self, measurement: &Measurement, stop: impl Future<Output = ()>) -> Result<Measured> {
        ready::check(self, &measurement.plan()).await?;
        let folder = Folder::create_cost(&self.root, &measurement.run)?;
        folder.write_json(Folder::MEASUREMENT, measurement)?;
        let went = tokio::select! {
            went = self.measure_in(measurement, &folder) => went,
            // Dropping the other branch stops Lifeline, the proxy and the clients.
            () = stop => Err(anyhow!("it was stopped by hand")),
        };
        let left = self.clean_up(&measurement.run).await;
        Ok(Measured { figures: self.finish(&folder, went), left })
    }

    /// Makes the saved files fit to be published, and saves the numbers, or why there are none.
    fn finish(&self, folder: &Folder, went: Result<Figures>) -> Result<Figures> {
        self.hide_key(folder)?;
        match &went {
            Ok(figures) => folder.write_json(Folder::COST, figures)?,
            Err(error) => folder.write(Folder::BROKE_OFF, &format!("{error:#}\n"))?,
        }
        went.with_context(|| format!("measurement {} broke off", folder.run()))
    }
}
