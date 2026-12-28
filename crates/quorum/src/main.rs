//! The `quorum` command.

use std::hash::{BuildHasher, RandomState};
use std::io::stdout;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow, ensure};
use clap::{Args, Parser, Subcommand};
use jiff::Timestamp;
use tokio::signal::unix::{SignalKind, signal};

use resurgo_quorum::keep::Folder;
use resurgo_quorum::lab::Lab;
use resurgo_quorum::run::limits::Limits;
use resurgo_quorum::run::plan::{Fault, Plan};
use resurgo_quorum::run::{Quorum, clean, fault, tested};

#[derive(Parser)]
#[command(
    name = "quorum",
    version,
    about = "Breaks the test cluster on purpose, and checks whether Resurgo kept its promises"
)]
struct Arguments {
    #[command(flatten)]
    places: Places,
    #[command(subcommand)]
    command: Command,
}

#[derive(Args)]
struct Places {
    /// The repository's folder.
    #[arg(long, global = true, default_value = ".")]
    root: PathBuf,
    /// The folder of the cluster that `scripts/build.sh` made. ~/cluster if not given.
    #[arg(long, global = true)]
    cluster: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    /// Make one run: load, a fault, the recovery, and a verdict.
    Run {
        #[arg(long)]
        fault: Fault,
        /// Decides when the fault comes. The same seed always gives the same moment. Any if not given.
        #[arg(long)]
        seed: Option<u64>,
    },
    /// Remove what a run left in the cluster, if Quorum was killed before it could.
    Clean { run: String },
}

#[tokio::main]
async fn main() -> ExitCode {
    let Arguments { places, command } = Arguments::parse();
    let done = match command {
        Command::Run { fault, seed } => run(places, fault, seed).await,
        Command::Clean { run } => clean(places, &run).await.map(|()| true),
    };
    match done {
        Ok(true) => ExitCode::SUCCESS,
        // A promise was broken.
        Ok(false) => ExitCode::from(1),
        // There is no verdict.
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::from(2)
        }
    }
}

async fn run(places: Places, fault: Fault, seed: Option<u64>) -> Result<bool> {
    fault::known(fault)?;
    let quorum = places.quorum()?;
    tested::build(&quorum.root)?;
    // Small enough to type, and for programs that keep numbers as fractions.
    let seed = seed.unwrap_or_else(|| RandomState::new().hash_one(0) % 1_000_000);
    let name = Timestamp::now().strftime("r-%Y%m%d-%H%M%S").to_string();
    let plan = Plan::new(name, fault, seed, tested::commit(&quorum.root)?);
    let judged = quorum.run(&plan, stopped()?).await?;
    let shown = resurgo_report::one(&quorum.root, &plan.run, resurgo_report::CODE_FREEZE.parse()?);
    let shown = shown.map_err(|problems| {
        let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
        anyhow!("the report refuses this run: {}", problems.join("\n"))
    })?;
    print!("\n{}", shown.screen(resurgo_report::colour(&stdout())));
    Ok(judged.passed)
}

async fn clean(places: Places, run: &str) -> Result<()> {
    let quorum = places.quorum()?;
    let others = quorum.lab.host.others()?;
    ensure!(others.is_empty(), "a run is still going on: {}", others.join(", "));
    let folder = Folder::open(&quorum.root, run)?;
    let plan = folder.read(Folder::PLAN)?.context("the run has no plan, so it made nothing")?;
    let plan = serde_json::from_str(&plan).context("the run's plan can't be read")?;
    clean::up(&quorum.lab, &plan, &quorum.notes, &quorum.limits).await
}

impl Places {
    fn quorum(self) -> Result<Quorum> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let cluster = self.cluster.unwrap_or_else(|| home.join("cluster"));
        let root = self.root.canonicalize().with_context(|| format!("cannot find {}", self.root.display()))?;
        Ok(Quorum {
            lab: Lab::find(&root, &cluster, &home.join(".local/bin/vx"))?,
            lifeline: root.join("target/release/resurgo"),
            root,
            notes: cluster.join("quorum"),
            limits: Limits::default(),
        })
    }
}

/// Done when somebody wants Quorum to stop: with Ctrl-C, with `kill`, or by closing the terminal.
fn stopped() -> Result<impl Future<Output = ()>> {
    let listen = |kind| signal(kind).context("cannot listen for signals");
    let mut interrupt = listen(SignalKind::interrupt())?;
    let (mut terminate, mut hangup) = (listen(SignalKind::terminate())?, listen(SignalKind::hangup())?);
    Ok(async move {
        tokio::select! {
            _ = interrupt.recv() => {}
            _ = terminate.recv() => {}
            _ = hangup.recv() => {}
        }
    })
}
