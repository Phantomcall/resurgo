//! The `resurgo` command.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::Context as _;
use clap::{Parser, Subcommand};

use resurgo_lifeline::cluster::Cluster;
use resurgo_lifeline::config::Config;
use resurgo_lifeline::engine::{self, Engine, Request};
use resurgo_lifeline::journal::{Journal, Outcome, Recovery};
use resurgo_lifeline::recover::{self, Context};
use resurgo_lifeline::show::{Screen, Trouble};
use resurgo_lifeline::status::Status;
use resurgo_lifeline::virtax_cluster::Virtax;
use resurgo_lifeline::{power, proxy};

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
async fn main() -> ExitCode {
    let arguments = Arguments::parse();
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let screen = Screen::of(&std::io::stderr());
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).with_ansi(screen.colour).init();
    match act(arguments).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(trouble) => {
            eprint!("{}", screen.trouble(&trouble));
            ExitCode::FAILURE
        }
    }
}

async fn act(Arguments { config: file, command }: Arguments) -> Result<(), Trouble> {
    let config = Config::read(&file).map_err(|error| {
        let next = match file.exists() {
            true => "correct that file, then try again",
            false => "go to the folder that has it, or name the file with `--config`",
        };
        Trouble::from(&error, next)
    })?;
    match command {
        Command::Run => run(config).await,
        Command::Status => status(&config).await,
        Command::Restore { machine, point } => restore(config, machine, point).await,
    }
}

async fn connect(config: &Config) -> Result<Virtax, Trouble> {
    Virtax::connect(config.watch_port).await.map_err(|error| {
        Trouble::from(
            &anyhow::Error::new(error).context("cannot connect to virtax"),
            "set VIRTAX_API to its address and VIRTAX_API_KEY to its key. For the cluster from `scripts/`, README.md has \
             the line under \"Protect a machine\"",
        )
    })
}

fn no_answer(error: &anyhow::Error) -> Trouble {
    Trouble::from(
        error,
        "check that virtax runs, and that VIRTAX_API and VIRTAX_API_KEY are right. `vx machine list` asks it the same",
    )
}

/// Only one Lifeline may work on a state directory. None when another one does.
fn lock(state_dir: &Path) -> Result<Option<File>, Trouble> {
    let path = state_dir.join("lock");
    let open = || {
        std::fs::create_dir_all(state_dir).with_context(|| format!("cannot make {}", state_dir.display()))?;
        let file = File::create(&path).with_context(|| format!("cannot open {}", path.display()))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(file)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error).with_context(|| format!("cannot lock {}", path.display())),
        }
    };
    open().map_err(|error: anyhow::Error| Trouble::with_state(&error, state_dir))
}

async fn context(config: Config) -> Result<Arc<Context<Virtax, power::Commands>>, Trouble> {
    let proxy = match config.strict {
        true => Some(proxy::Http::new(&config.proxy)),
        false => None,
    };
    let proxy = proxy.transpose().map_err(|error| Trouble::from(&error, "correct proxy in the settings file"))?;
    Ok(Arc::new(Context {
        cluster: connect(&config).await?,
        power: power::Commands(config.power.clone()),
        proxy: proxy.map(|proxy| Box::new(proxy) as _),
        journal: Journal::open(&config.state_dir).map_err(|error| Trouble::with_state(&error, &config.state_dir))?,
        config,
        started: tokio::time::Instant::now(),
        fencing: Default::default(),
        watch: Default::default(),
    }))
}

async fn run(config: Config) -> Result<(), Trouble> {
    let state_dir = config.state_dir.clone();
    let Some(_lock) = lock(&state_dir)? else {
        return Err(Trouble::new(
            format!("Lifeline is already running with {}", state_dir.display()),
            "nothing, it does its work. To start it with other settings, stop that one first",
        ));
    };
    let engine = Engine::start(context(config).await?).map_err(|error| Trouble::with_state(&error, &state_dir))?;
    let mut terminate =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM can be listened for");
    tokio::select! {
        () = engine.run() => {}
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
    tracing::info!("stopped. A recovery under way carries on when Lifeline starts again");
    Ok(())
}

async fn restore(config: Config, machine: String, point: Option<String>) -> Result<(), Trouble> {
    let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let request = Request { id: nanos.to_string(), machine, point };
    let state_dir = config.state_dir.clone();
    let with_state = |error| Trouble::with_state(&error, &state_dir);
    let ended = match lock(&state_dir)? {
        Some(_lock) => {
            let context = context(config).await?;
            let all = context.journal.load().map_err(with_state)?;
            if let Some(open) = all.iter().find(|one| one.is_running()) {
                return Err(Trouble::new(
                    format!("a recovery of {} is not finished: {}", open.machine, open.id),
                    "start Lifeline with `resurgo run`, which carries on with it. Then try again",
                ));
            }
            let last = all.iter().rfind(|one| one.machine == request.machine && !one.refused);
            let machines = context
                .cluster
                .machines()
                .await
                .map_err(|why| no_answer(&anyhow::anyhow!("{why}").context("cannot list the machines")))?;
            let recovery = engine::requested(&context, &request, &machines, last);
            context.journal.save(&recovery).map_err(with_state)?;
            if recovery.is_running() { recover::run(context.clone(), recovery).await } else { recovery }
        }
        None => hand_over(&config, &request).await?,
    };
    if ended.result != Outcome::Done {
        return Err(Trouble::restoring(&ended));
    }
    print!("{}", Screen::of(&std::io::stdout()).restored(&ended));
    Ok(())
}

/// Lifeline is running, so it does the work. Shows its steps until it is done.
async fn hand_over(config: &Config, request: &Request) -> Result<Recovery, Trouble> {
    let with_state = |error| Trouble::with_state(&error, &config.state_dir);
    let leave = || {
        let dir = Request::dir(&config.state_dir);
        std::fs::create_dir_all(&dir).with_context(|| format!("cannot make {}", dir.display()))?;
        let part = dir.join(format!("{}.part", request.id));
        let written = std::fs::write(&part, serde_json::to_vec(request)?);
        written
            .and_then(|()| std::fs::rename(&part, part.with_extension("json")))
            .with_context(|| format!("cannot save the request in {}", dir.display()))
    };
    leave().map_err(with_state)?;
    let journal = Journal::open(&config.state_dir).map_err(with_state)?;
    let screen = Screen::of(&std::io::stdout());
    let mut shown = 0;
    let asked = std::time::Instant::now();
    println!("Lifeline is running, so it does the restore.");
    loop {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let all = journal.load().map_err(with_state)?;
        let Some(one) = all.into_iter().find(|one| one.request.as_ref() == Some(&request.id)) else {
            // The margin is for a Lifeline that took the request at the last moment.
            if asked.elapsed() > Request::VALID + Duration::from_secs(5) {
                return Err(Trouble::new(
                    format!(
                        "{} was not restored: Lifeline did not take the request, and now it will not",
                        request.machine
                    ),
                    format!(
                        "look at its log. It may be busy with another recovery of {}, or not reach virtax. Then try again",
                        request.machine
                    ),
                ));
            }
            continue;
        };
        for step in shown..one.steps.len() {
            println!("{}", screen.step(&one, step));
        }
        shown = one.steps.len();
        if !one.is_running() {
            return Ok(one);
        }
    }
}

async fn status(config: &Config) -> Result<(), Trouble> {
    let cluster = connect(config).await?;
    let status = Status::read(&cluster, config).await.map_err(|error| {
        // What Lifeline keeps on disk, or an answer from virtax.
        let on_disk = error.chain().any(|cause| cause.is::<std::io::Error>() || cause.is::<serde_json::Error>());
        if on_disk { Trouble::with_state(&error, &config.state_dir) } else { no_answer(&error) }
    })?;
    print!("{}", Screen::of(&std::io::stdout()).status(&status, config.snapshot_every, jiff::Timestamp::now()));
    Ok(())
}
