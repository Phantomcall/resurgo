//! Carries out one measurement: the steps, in their order.

use std::fs::File;
use std::io::BufReader;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::time::sleep;

use super::figures::Figures;
use super::measurement::{Case, Measurement};
use super::snapshots;
use crate::history;
use crate::keep::Folder;
use crate::run::{Quorum, service};
use crate::time::now_ns;
use crate::watch::{self, Lifeline};

impl Quorum {
    pub(super) async fn measure_in(&self, measurement: &Measurement, folder: &Folder) -> Result<Figures> {
        let Self { lab, limits, .. } = self;
        let plan = measurement.plan();
        let service = service::make(lab, &plan, limits).await?;
        let proxy = match measurement.case {
            Case::Strict => Some(self.strict_proxy(&service, folder).await?),
            Case::Without | Case::With => None,
        };
        let control = proxy.as_ref().map(|_| self.proxy.control);
        let lifeline = match measurement.case {
            Case::Without => None,
            Case::With | Case::Strict => {
                let lifeline = Lifeline::start(lab, &self.lifeline, &self.notes(&plan), control, folder)?;
                let protected = service::protected(lab, &plan, limits).await;
                protected.with_context(|| format!("see {}", folder.path(Folder::LIFELINE_LOG).display()))?;
                Some(lifeline)
            }
        };
        let entrance = proxy.as_ref().map_or(service.public.clone(), |_| self.proxy.clients.to_string());
        let host = watch::host(folder.lines(Folder::HOST)?);
        let load = watch::load(&plan, &entrance, folder.lines(Folder::HISTORY)?);
        sleep(Duration::from_millis(measurement.warm_up_ms)).await;
        let from_ns = now_ns();
        sleep(Duration::from_millis(measurement.measured_ms)).await;
        // First the clients, because in strict mode their last replies still need a snapshot.
        let counted = load.stop().await?;
        host.stop().await?;
        // If one of them had ended by itself, this measured something else than it says.
        if let Some(lifeline) = lifeline {
            lifeline.stop(limits.stopping).await?;
        }
        if let Some(proxy) = proxy {
            proxy.stop(limits.stopping).await?;
        }

        let history = folder.path(Folder::HISTORY);
        let history = File::open(&history).with_context(|| format!("cannot read {}", history.display()))?;
        let calls = history::read(Folder::HISTORY, &plan.run, counted, BufReader::new(history))?;
        let log = folder.read(Folder::LIFELINE_LOG)?.unwrap_or_default();
        Figures::new(measurement.clone(), from_ns, &calls, &snapshots::read(&log)?)
    }
}
