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
use resurgo_quorum::run::complain::{advise, complain};
use resurgo_quorum::run::cost::{saved::saved, table::table};
use resurgo_quorum::run::ended::{self, Ended};
use resurgo_quorum::run::harder::{Event, Second};
use resurgo_quorum::run::limits::Limits;
use resurgo_quorum::run::plan::{Fault, Plan};
use resurgo_quorum::run::{Quorum, name, replay, say, shown, tested};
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
        /// What else goes wrong, in the middle of the recovery. Such a run is saved apart, and never counted.
        #[arg(long)]
        then: Option<Event>,
        /// Let the clients write through the strict proxy. Then no write that was confirmed may be lost.
        #[arg(long)]
        strict: bool,
        /// Decides when each thing goes wrong. The same seed always gives the same moments. Any if not given.
        #[arg(long)]
        seed: Option<u64>,
    },
    /// Show it all once: load, a power cut, the recovery and a verdict. This is `run --fault power --strict`, live.
    Demo,
    /// Make a saved run again: the same fault at the same moment, as a new run.
    Replay { run: String },
    /// Measure what snapshots cost: how much is written without Resurgo, with it, and in strict mode. Breaks nothing.
    Cost {
        /// One takes about 5 minutes. Three put each case in each place once. 0 only shows what is saved.
        #[arg(long, default_value_t = 3)]
        rounds: u32,
    },
    /// Remove what a run left in the cluster, if Quorum was killed before it could, or if it failed to.
    Clean { run: String },
}

#[tokio::main]
async fn main() -> ExitCode {
    let Arguments { places, command } = Arguments::parse();
    let done = match command {
        Command::Run { fault, then, strict, seed } => run(places, fault, then, strict, seed).await,
        Command::Demo => demo(places).await,
        Command::Replay { run } => replay(places, &run).await,
        Command::Cost { rounds } => cost(places, rounds).await,
        Command::Clean { run } => {
            let next = format!("try again: target/release/quorum clean {run}");
            places.clean(&run).await.map(|()| 0).map_err(|error| advise(error, &next))
        }
    };
    let code = done.unwrap_or_else(|error| {
        complain(&advise(error, "try again. If it stays, crates/quorum/README.md says how a run works"));
        ended::code(None, false)
    });
    code.into()
}

async fn run(places: Places, fault: Fault, then: Option<Event>, strict: bool, seed: Option<u64>) -> Result<u8> {
    make_new(&places.quorum()?, fault, then, strict, seed).await
}

async fn demo(places: Places) -> Result<u8> {
    let quorum = Quorum { live: true, ..places.quorum()? };
    println!("Clients write to a service on a small cluster. Then one server loses its power,");
    println!("for real. The service has to come back by itself, with every write that it");
    println!("confirmed. This takes about a minute and a half, and more the first time, to");
    println!("build the programs.");
    make_new(&quorum, Fault::Power, None, true, None).await
}

async fn make_new(quorum: &Quorum, fault: Fault, then: Option<Event>, strict: bool, seed: Option<u64>) -> Result<u8> {
    // Small enough to type, and for programs that keep numbers as fractions.
    let seed = seed.unwrap_or_else(|| RandomState::new().hash_one(0) % 1_000_000);
    // Before anything is built, because a wrong word is known at once.
    let second = then.map(|event| Second::new(event, fault, seed)).transpose()?;
    let commit = version(quorum)?;
    make(quorum, &Plan { second, ..Plan::new(name::new(), fault, strict, seed, commit) }).await
}

async fn replay(places: Places, run: &str) -> Result<u8> {
    let quorum = places.quorum()?;
    let old = Plan::of(&Folder::open(&quorum.root, run)?)?;
    let commit = version(&quorum)?;
    let plan = replay::plan(&old, name::new(), commit);
    say(&replay::about(&old, &plan));
    make(&quorum, &plan).await
}

async fn cost(places: Places, rounds: u32) -> Result<u8> {
    let root = places.root()?;
    if rounds > 0 {
        let quorum = places.quorum()?;
        let commit = version(&quorum)?;
        let done = quorum.cost(rounds, &commit, stopped()?).await;
        let next = "try again. What was measured is saved, and this shows it: target/release/quorum cost --rounds 0";
        if let Some(left) = done.map_err(|error| advise(error, next))? {
            complain(&anyhow!("{left}"));
            return Ok(ended::code(None, true));
        }
    }
    print!("\n{}", table(&saved(&root)?));
    Ok(0)
}

/// Builds what is tested, and says which version it is.
fn version(quorum: &Quorum) -> Result<String> {
    tested::build(&quorum.root)?;
    let commit = tested::commit(&quorum.root);
    commit
        .map_err(|error| advise(error, "use a clone that git made. Without git, nobody knows which version is tested"))
}

/// Makes the run, shows how it ended, and gives the exit code for that.
async fn make(quorum: &Quorum, plan: &Plan) -> Result<u8> {
    let began = quorum.run(plan, stopped()?).await;
    let nothing = "nothing was changed, so try again in a minute. A server may still be starting";
    let Ended { verdict, left } = began.map_err(|error| advise(error, nothing))?;
    let mut passed = verdict.and_then(|judged| show(quorum, plan, &judged));
    // If something is left in the cluster, that has to go first, and it is said below.
    if left.is_none() {
        let place = Folder::open(&quorum.root, &plan.run)?.place(&quorum.root);
        let again = format!("try again. Nothing is left in the cluster. What was saved is in {place}");
        passed = passed.map_err(|error| advise(error, &again));
    }
    if let Err(error) = &passed {
        complain(error);
    }
    // The last line of all, or nobody sees it below a good verdict.
    if let Some(left) = &left {
        complain(&anyhow!("{left}"));
    }
    Ok(ended::code(passed.ok(), left.is_some()))
}

/// Shows the verdict. `true` if every promise was kept.
fn show(quorum: &Quorum, plan: &Plan, judged: &Judgement) -> Result<bool> {
    if plan.second.is_some() {
        let place = Folder::open(&quorum.root, &plan.run)?.place(&quorum.root);
        print!("\n{}", shown::screen(plan, judged, &place));
        return Ok(judged.passed);
    }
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

    fn root(&self) -> Result<PathBuf> {
        let root = self.root.canonicalize().with_context(|| format!("cannot find {}", self.root.display()));
        root.map_err(|error| advise(error, "say with --root where the repository is"))
    }

    fn quorum(self) -> Result<Quorum> {
        let home = PathBuf::from(
            std::env::var_os("HOME").context("HOME is not set\nNext: set it to your own folder, such as /home/you")?,
        );
        let root = self.root()?;
        let cluster = self.cluster.unwrap_or_else(|| home.join("cluster"));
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
            live: false,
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
