//! The `quorum` command.

use std::hash::{BuildHasher, RandomState};
use std::io::stdout;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result, anyhow};
use clap::{Args, Parser, Subcommand};
use tokio::signal::unix::{SignalKind, signal};

use resurgo_quorum::judge::Judgement;
use resurgo_quorum::keep::Folder;
use resurgo_quorum::lab::Lab;
use resurgo_quorum::run::ended::{self, Ended};
use resurgo_quorum::run::limits::Limits;
use resurgo_quorum::run::plan::{Fault, Plan};
use resurgo_quorum::run::{Quorum, fault, name, replay, say, tested};
use resurgo_quorum::watch::ProxyPlace;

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
        /// Confirm no write before a snapshot has it. Then none that was confirmed may be lost.
        #[arg(long)]
        strict: bool,
        /// Decides when the fault comes. The same seed always gives the same moment. Any if not given.
        #[arg(long)]
        seed: Option<u64>,
    },
    /// Make a saved run again: the same fault at the same moment, as a new run.
    Replay { run: String },
    /// Remove what a run left in the cluster, if Quorum was killed before it could, or if it failed to.
    Clean { run: String },
}

#[tokio::main]
async fn main() -> ExitCode {
    let Arguments { places, command } = Arguments::parse();
    let done = match command {
        Command::Run { fault, strict, seed } => run(places, fault, strict, seed).await,
        Command::Replay { run } => replay(places, &run).await,
        Command::Clean { run } => places.clean(&run).await.map(|()| 0),
    };
    let code = done.unwrap_or_else(|error| {
        eprintln!("Error: {error:#}");
        ended::code(None, false)
    });
    code.into()
}

async fn run(places: Places, fault: Fault, strict: bool, seed: Option<u64>) -> Result<u8> {
    fault::known(fault)?;
    let quorum = places.quorum()?;
    // Small enough to type, and for programs that keep numbers as fractions.
    let seed = seed.unwrap_or_else(|| RandomState::new().hash_one(0) % 1_000_000);
    let commit = version(&quorum)?;
    let plan = Plan::new(name::new(), fault, strict, seed, commit);
    make(&quorum, &plan).await
}

async fn replay(places: Places, run: &str) -> Result<u8> {
    let quorum = places.quorum()?;
    let old = Plan::of(&Folder::open(&quorum.root, run)?)?;
    fault::known(old.fault)?;
    let commit = version(&quorum)?;
    let plan = replay::plan(&old, name::new(), commit);
    say(&replay::about(&old, &plan));
    make(&quorum, &plan).await
}

/// Builds what is tested, and says which version it is.
fn version(quorum: &Quorum) -> Result<String> {
    tested::build(&quorum.root)?;
    tested::commit(&quorum.root)
}

/// Makes the run, shows how it ended, and gives the exit code for that.
async fn make(quorum: &Quorum, plan: &Plan) -> Result<u8> {
    let Ended { verdict, left } = quorum.run(plan, stopped()?).await?;
    let passed = verdict.and_then(|judged| show(quorum, plan, &judged));
    if let Err(error) = &passed {
        eprintln!("Error: {error:#}");
    }
    // The last line of all, or nobody sees it below a good verdict.
    if let Some(left) = &left {
        eprintln!("Error: {left}");
    }
    Ok(ended::code(passed.ok(), left.is_some()))
}

/// Shows the verdict. `true` if every promise was kept.
fn show(quorum: &Quorum, plan: &Plan, judged: &Judgement) -> Result<bool> {
    let shown = resurgo_report::one(&quorum.root, &plan.run, resurgo_report::CODE_FREEZE.parse()?);
    let shown = shown.map_err(|problems| {
        let problems: Vec<_> = problems.iter().map(ToString::to_string).collect();
        anyhow!("the report refuses this run: {}", problems.join("\n"))
    })?;
    print!("\n{}", shown.screen(resurgo_report::colour(&stdout())));
    Ok(judged.passed)
}

impl Places {
    async fn clean(self, run: &str) -> Result<()> {
        self.quorum()?.clean(run).await
    }

    fn quorum(self) -> Result<Quorum> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let cluster = self.cluster.unwrap_or_else(|| home.join("cluster"));
        let root = self.root.canonicalize().with_context(|| format!("cannot find {}", self.root.display()))?;
        Ok(Quorum {
            lab: Lab::find(&root, &cluster, &home.join(".local/bin/vx"))?,
            lifeline: root.join("target/release/resurgo"),
            // The clients run on this host too, so nobody else has to reach it.
            proxy: ProxyPlace {
                program: root.join("target/release/resurgo-proxy"),
                clients: ([127, 0, 0, 1], 7701).into(),
                control: ([127, 0, 0, 1], 7700).into(),
            },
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
