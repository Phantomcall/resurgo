use std::fs::OpenOptions;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use resurgo_load::{Plan, run};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::watch;

const STOPPING: &str = "Stopping: each client finishes its call. Press Ctrl-C or send SIGTERM again to quit at once.";

/// Writes numbered records to the demo service and logs every call, one JSON line each.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// The service, such as 10.77.0.100:30001 or http://10.77.0.100:30001.
    #[arg(long)]
    target: String,
    /// The run's id, written on every line.
    #[arg(long)]
    run: Option<String>,
    /// How many clients write at the same time.
    #[arg(long, default_value_t = 8)]
    clients: usize,
    /// Clients are called <run>-<prefix>1, <run>-<prefix>2 and so on. Give each load process of a run its own.
    #[arg(long, default_value = "c")]
    prefix: String,
    /// How long one call may take before it counts as unknown. Use 60s or more in strict mode, where replies wait for
    /// a snapshot and, during a recovery, for the new copy.
    #[arg(long, default_value = "10s", value_parser = humantime::parse_duration)]
    timeout: Duration,
    /// Stop after this long. Without it, stop with Ctrl-C or SIGTERM.
    #[arg(long, value_parser = humantime::parse_duration)]
    duration: Option<Duration>,
    /// How many bytes each written value has.
    #[arg(long, default_value_t = 32)]
    value_bytes: usize,
    /// The longest wait after a confirmed write. Each wait is random. Use about 1s in strict mode: without it, every
    /// client writes just before a snapshot, and a proxy that releases replies too early goes unnoticed.
    #[arg(long, default_value = "0s", value_parser = humantime::parse_duration)]
    pause: Duration,
    /// The history file. New lines are added at its end.
    #[arg(long, default_value = "history.jsonl")]
    out: PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();
    let target = if args.target.contains("://") { args.target } else { format!("http://{}", args.target) };
    let run_id = args.run.unwrap_or_else(|| format!("r-{}", jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S")));
    if let Some(folder) = args.out.parent().filter(|folder| !folder.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder).with_context(|| format!("cannot make {}", folder.display()))?;
    }
    let history = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&args.out)
        .with_context(|| format!("cannot open {}", args.out.display()))?;

    // SIGTERM, as a plain `kill` sends it, counts as a Ctrl-C. Set up before the first call, so none can be missed.
    let mut terminate = signal(SignalKind::terminate()).context("cannot listen for SIGTERM")?;
    let (stopping, stop) = watch::channel(false);
    let duration = args.duration;
    tokio::spawn(async move {
        let elapsed = async {
            match duration {
                Some(duration) => tokio::time::sleep(duration).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            () = elapsed => {}
            _ = tokio::signal::ctrl_c() => eprintln!("{STOPPING}"),
            _ = terminate.recv() => eprintln!("{STOPPING}"),
        }
        let _ = stopping.send(true);
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = terminate.recv() => {}
        }
        eprintln!("Quit before every call ended. The history misses the calls that were still open.");
        std::process::exit(130);
    });

    eprintln!("Run {run_id}: {} clients writing to {target}. History in {}.", args.clients, args.out.display());
    let plan = Plan {
        target,
        run: run_id.clone(),
        clients: args.clients,
        prefix: args.prefix,
        timeout: args.timeout,
        value_bytes: args.value_bytes,
        pause: args.pause,
    };
    let totals = run(plan, history, stop).await?;
    println!(
        "Run {run_id}: {} confirmed, {} failed, {} unknown. History in {}.",
        totals.ok,
        totals.failed,
        totals.unknown,
        args.out.display()
    );
    Ok(())
}
