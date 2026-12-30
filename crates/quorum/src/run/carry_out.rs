//! Carries out a plan: the steps of a run, in their order. Each time is saved as soon as it is known.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use tokio::time::sleep;

use super::copies::Before;
use super::direct::Direct;
use super::harder::Event;
use super::plan::Plan;
use super::service::{self, Service};
use super::wait::until;
use super::{Quorum, fault, recovery, say, second, worker};
use crate::evidence::Returned;
use crate::history::Answer;
use crate::http::Http;
use crate::keep::{Counted, Folder, Moments};
use crate::lab::other_worker;
use crate::time::now_ns;
use crate::watch::{self, Lifeline, Proxy};

impl Quorum {
    pub(super) async fn carry_out(&self, plan: &Plan, folder: &Folder) -> Result<()> {
        let Self { lab, limits, .. } = self;
        let mut moments = Moments::default();
        let save = |moments: &Moments| folder.write_json(Folder::MOMENTS, moments);

        self.part(1, "Load");
        let before = Before::count(lab, limits.worker).await?;
        say(&format!("run {}: making a machine on {}", plan.run, plan.worker));
        let service = service::make(lab, plan, limits).await?;
        // Before Lifeline, which looks for it at once.
        let proxy = match plan.strict {
            true => Some(self.strict_proxy(&service, folder).await?),
            false => None,
        };
        let control = proxy.as_ref().map(|_| self.proxy.control);
        let mut lifeline = Lifeline::start(lab, &self.lifeline, &self.notes(plan), control, folder)?;
        let protected = service::protected(lab, plan, limits).await;
        protected.with_context(|| format!("see {}", folder.path(Folder::LIFELINE_LOG).display()))?;
        moments.clock = Some(lab.servers.clock("ctl-0").await?);
        let mut direct = Direct::new(lab, plan, service.direct, folder.lines(Folder::DIRECT)?);
        let first = direct.write().await?;
        ensure!(matches!(first, Answer::Confirmed { .. }), "the new service didn't take a write: {first:?}");

        let label = service::snapshots(plan);
        let snapshots = watch::snapshots(&lab.vx, label.clone());
        let host = watch::host(folder.lines(Folder::HOST)?);
        // Past the strict proxy, because it asks whether the service is back, and not whether a write is safe.
        let probe = watch::probe(&service.public, folder.lines(Folder::PROBE)?)?;
        let entrance = proxy.as_ref().map_or(service.public.clone(), |_| self.proxy.clients.to_string());
        let load = watch::load(plan, &entrance, folder.lines(Folder::HISTORY)?);
        let after = Duration::from_millis(plan.fault_after_ms);
        say(&format!("it is protected. The clients write, and the fault comes in {:.1} s", after.as_secs_f32()));
        let live = if self.live { Some(watch::live(folder, after)?) } else { None };
        sleep(after).await;

        self.part(2, "Power cut");
        let done = fault::cause(lab, plan.fault, &plan.worker).await?;
        (moments.fault_ns, moments.power_off_ns) = (Some(done.began_ns), done.power_off_ns);
        save(&moments)?;
        say(&fault::about(plan.fault, &plan.worker));
        let power_off = watch::power_off(&lab.power, &plan.worker);
        self.part(3, "Recovery");
        // After the second event, the old worker is the one that lost its power last.
        let mut old = plan.worker.as_str();
        if let Some(planned) = &plan.second
            && let Some(done) = second::cause(self, plan, planned, &mut lifeline).await?
        {
            moments.second_ns = Some(done.at_ns);
            moments.power_off_ns = done.power_off_ns.or(moments.power_off_ns);
            if planned.event == Event::NewWorkerDies {
                old = other_worker(old);
            }
            save(&moments)?;
        }
        let recovery = recovery::wait(&lifeline, folder, limits.recovery).await?;
        let seen = power_off.stop().await?;
        (moments.still_on_ns, moments.power_off_ns) = (seen.on_ns, moments.power_off_ns.or(seen.off_ns));
        if plan.second.is_some() {
            second::ensure_it_happened(moments.second_ns.is_some(), recovery.as_ref())?;
        }
        moments.snapshot = recovery::snapshot(&lab.vx, &label, snapshots, recovery.as_ref()).await?;
        save(&moments)?;
        sleep(limits.settle).await;
        // What it can't show is no error of the run.
        if let Some(live) = live
            && let Err(error) = live.stop().await
        {
            say(&format!("cannot show what happens: {error:#}"));
        }

        self.part(4, "Check");
        say(&match moments.power_off_ns {
            Some(_) => {
                format!("bringing {old} back. The old copy must not come back with it. This takes half a minute")
            }
            None => format!("the power of {old} was never off. Looking which copies run"),
        });
        match self.old_worker(old, &before, &mut direct).await {
            Ok(returned) => moments.returned = Some(returned),
            // The judge says what can't be checked without it.
            Err(error) => say(&format!("cannot look at the old worker: {error:#}")),
        }
        save(&moments)?;

        let (clients, probes) = (load.stop().await?, probe.stop().await?);
        host.stop().await?;
        // Neither is an error of the run: the judge decides whether the promises were kept all the same.
        if let Err(error) = lifeline.stop(limits.stopping).await {
            say(&format!("{error:#}. See {}", folder.path(Folder::LIFELINE_LOG).display()));
        }
        if let Some(proxy) = proxy
            && let Err(error) = proxy.stop(limits.stopping).await
        {
            say(&format!("{error:#}. See {}", folder.path(Folder::PROXY_LOG).display()));
        }
        // Only now, because this has to come after the last write of all.
        self.read_log(&service, folder).await?;
        moments.counted = Some(Counted { clients, direct: direct.counted, probes });
        save(&moments)
    }

    fn part(&self, number: u8, title: &str) {
        if self.live {
            say::part(number, title);
        }
    }

    pub(super) async fn strict_proxy(&self, service: &Service, folder: &Folder) -> Result<Proxy> {
        say("strict mode: a proxy remembers every write, and tells a new copy what its snapshot does not have");
        let proxy = Proxy::start(&self.proxy, &service.public, folder).await;
        proxy.with_context(|| format!("see {}", folder.path(Folder::PROXY_LOG).display()))
    }

    /// Where Lifeline keeps its notes about this run.
    pub(super) fn notes(&self, plan: &Plan) -> PathBuf {
        self.notes.join(&plan.run)
    }

    /// The old copy must not come back with its worker. So virtax gets time to start it, and then Quorum writes to its
    /// address and looks into both workers' kernels.
    async fn old_worker(&self, worker: &str, before: &Before, direct: &mut Direct<'_>) -> Result<Returned> {
        let Self { lab, limits, .. } = self;
        worker::bring_back(lab, worker, limits.worker).await?;
        let back_ns = now_ns();
        sleep(limits.returned).await;
        direct.write().await?;
        let copies = before.copies(lab, limits.worker).await?;
        Ok(Returned { back_ns, machines: copies.on(worker), copies: Some(copies.all()) })
    }

    /// Saves all that the service still has. If it doesn't answer, there is no file, and that is evidence too.
    async fn read_log(&self, service: &Service, folder: &Folder) -> Result<()> {
        let (http, log) = (Http::new(), format!("http://{}/log?from=0", service.public).parse()?);
        let limit = self.limits.log;
        match until("the service's log", limit, async || http.get(&log, limit).await.map(Some)).await {
            Ok(text) => folder.write(Folder::STORED, &text),
            Err(error) => {
                say(&format!("cannot read what the service has: {error:#}"));
                Ok(())
            }
        }
    }
}
