//! Lifeline: it snapshots protected virtax machines, and brings them back on another worker when theirs dies.

mod cluster;
mod config;
mod detect;
mod engine;
#[cfg(test)]
mod fake;
mod journal;
mod power;
mod proxy;
mod recover;
mod snapshots;
#[cfg(test)]
mod tests;
mod virtax_cluster;

use std::collections::BTreeMap;
use std::fs::{File, TryLockError};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use clap::{Parser, Subcommand};

use cluster::{Cluster, Phase};
use config::Config;
use engine::{Engine, Request};
use journal::{Journal, Outcome, Recovery};
use recover::Context;
use virtax_cluster::Virtax;

#[derive(Parser)]
#[command(name = "resurgo", version, about = "Brings virtax machines back with their memory when a worker dies")]
struct Arguments {
    /// The settings file.
    #[arg(long, global = true, default_value = "resurgo.toml")]
    config: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Start Lifeline.
    Run,
    /// Show protected machines.
    Status,
    /// Restore a machine from a kept point. If it is running, that copy is stopped first.
    Restore {
        machine: String,
        /// The point to use. The newest ready one if not given.
        #[arg(long)]
        point: Option<String>,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let arguments = Arguments::parse();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let colour = std::io::stderr().is_terminal();
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).with_ansi(colour).init();
    let config = Config::read(&arguments.config)?;
    match arguments.command {
        Command::Run => run(config).await,
        Command::Status => status(&config).await,
        Command::Restore { machine, point } => restore(config, machine, point).await,
    }
}

async fn connect() -> Result<Virtax> {
    Virtax::connect().await.context("cannot connect to virtax. Set VIRTAX_API and VIRTAX_API_KEY")
}

/// Only one Lifeline may work on a state directory. None when another one does.
fn lock(state_dir: &Path) -> Result<Option<File>> {
    std::fs::create_dir_all(state_dir).with_context(|| format!("cannot make {}", state_dir.display()))?;
    let path = state_dir.join("lock");
    let file = File::create(&path).with_context(|| format!("cannot open {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error).with_context(|| format!("cannot lock {}", path.display())),
    }
}

async fn context(config: Config) -> Result<Arc<Context<Virtax, power::Commands>>> {
    Ok(Arc::new(Context {
        cluster: connect().await?,
        power: power::Commands(config.power.clone()),
        proxy: match config.strict {
            true => Some(Box::new(proxy::Http::new(&config.proxy)?)),
            false => None,
        },
        journal: Journal::open(&config.state_dir)?,
        config,
        started: tokio::time::Instant::now(),
        fencing: Default::default(),
    }))
}

async fn run(config: Config) -> Result<()> {
    let Some(_lock) = lock(&config.state_dir)? else {
        bail!("Lifeline is already running with {}", config.state_dir.display());
    };
    let engine = Engine::start(context(config).await?)?;
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        () = engine.run() => {}
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
    tracing::info!("stopped. A recovery under way carries on when Lifeline starts again");
    Ok(())
}

async fn restore(config: Config, machine: String, point: Option<String>) -> Result<()> {
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_nanos();
    let request = Request { id: nanos.to_string(), machine, point };
    let ended = match lock(&config.state_dir)? {
        Some(_lock) => {
            let context = context(config).await?;
            let all = context.journal.load()?;
            if let Some(open) = all.iter().find(|one| one.is_running()) {
                bail!("{} of {} is not finished. `resurgo run` carries on with it", open.id, open.machine);
            }
            let last = all.iter().rfind(|one| one.machine == request.machine && !one.refused);
            let machines = context.cluster.machines().await.map_err(|why| anyhow::anyhow!("{why}"))?;
            let recovery = engine::requested(&context, &request, &machines, last);
            context.journal.save(&recovery)?;
            if recovery.is_running() { recover::run(context.clone(), recovery).await } else { recovery }
        }
        None => hand_over(&config, &request).await?,
    };
    match ended.result {
        Outcome::Done => {
            let or = |value: &Option<String>| value.clone().unwrap_or_default();
            println!("{} runs on {} from {}", ended.machine, or(&ended.to), or(&ended.point));
            Ok(())
        }
        _ if ended.may_retry => bail!("not restored: {}", ended.reason.unwrap_or_default()),
        _ => bail!("not restored: {}\nNext: {}", ended.reason.clone().unwrap_or_default(), ended.advice()),
    }
}

/// Lifeline is running, so it does the work. Shows its steps until it is done.
async fn hand_over(config: &Config, request: &Request) -> Result<Recovery> {
    let dir = Request::dir(&config.state_dir);
    std::fs::create_dir_all(&dir)?;
    let part = dir.join(format!("{}.part", request.id));
    std::fs::write(&part, serde_json::to_vec(request)?)?;
    std::fs::rename(&part, part.with_extension("json"))?;
    let journal = Journal::open(&config.state_dir)?;
    let mut shown = 0;
    let asked = std::time::Instant::now();
    println!("Lifeline is running, so it does the restore");
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let Some(one) = journal.load()?.into_iter().find(|one| one.request.as_ref() == Some(&request.id)) else {
            // The margin is for a Lifeline that took the request at the last moment.
            if asked.elapsed() > Request::VALID + Duration::from_secs(5) {
                bail!(
                    "not restored: Lifeline did not take the request, and now it will not. It may be busy with another \
                     recovery of {}, or not reach virtax. Its log says which",
                    request.machine
                );
            }
            continue;
        };
        for step in one.steps.iter().skip(shown) {
            println!("{}  {}", step.at, step.step.name());
        }
        shown = one.steps.len();
        if !one.is_running() {
            return Ok(one);
        }
    }
}

async fn status(config: &Config) -> Result<()> {
    let cluster = connect().await?;
    let mut latest = BTreeMap::new();
    if config.state_dir.join("recoveries").exists() {
        for one in Journal::open(&config.state_dir)?.load()?.into_iter().filter(|one| !one.refused) {
            latest.insert(one.machine.clone(), one);
        }
    }
    let machines = cluster.machines().await.map_err(|why| anyhow::anyhow!("cannot list the machines: {why}"))?;
    let mut rows = BTreeMap::new();
    for machine in machines.iter().filter(|machine| machine.is_protected()) {
        rows.insert(machine.name.clone(), Some(machine));
    }
    // A recovery that failed late has no machine to show for it.
    for one in latest.values().filter(|one| one.is_running() || one.blocks()) {
        rows.entry(one.machine.clone()).or_insert(None);
    }
    if rows.is_empty() {
        println!("No protected machines. Protect one with the label {}=true", cluster::PROTECT);
        return Ok(());
    }
    println!("{:<20} {:<12} {:<12} LAST SNAPSHOT", "MACHINE", "WORKER", "STATE");
    for (name, machine) in rows {
        let points = cluster.points(&name).await.map_err(|why| anyhow::anyhow!("cannot list the points: {why}"))?;
        let newest = recover::usable(points).into_iter().next();
        let last = latest.get(&name);
        let state = match last {
            Some(one) if one.is_running() => "recovering",
            Some(one) if one.blocks() => "failed",
            _ if newest.is_some() && machine.is_some_and(|machine| machine.phase == Phase::Running) => "protected",
            _ => "unprotected",
        };
        let snapshot = newest.map_or("none".to_owned(), |point| {
            let age = SystemTime::now().duration_since(point.made).unwrap_or_default().as_secs();
            format!("{age} s ago, {}", point.id)
        });
        let worker = machine.and_then(|machine| machine.worker.as_deref()).unwrap_or("-");
        println!("{name:<20} {worker:<12} {state:<12} {snapshot}");
        if let Some(one) = last.filter(|one| one.blocks()) {
            println!("  {}\n  Next: {}", one.reason.as_deref().unwrap_or_default(), one.advice());
        }
    }
    Ok(())
}
