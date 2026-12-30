use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use resurgo_api::live::Live;
use resurgo_api::sample::{Sample, Scene};
use resurgo_api::{Hub, follow};
use resurgo_lifeline::config::Config;
use resurgo_lifeline::power::Commands;
use resurgo_lifeline::virtax_cluster::Virtax;
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

/// The status API that the control room reads.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Lifeline's settings. The API reads its state, its power commands and `status_listen` from them.
    #[arg(long, default_value = "resurgo.toml")]
    config: PathBuf,
    /// Where to listen, instead of `status_listen`. Keep it on 127.0.0.1 and open the control room through an SSH
    /// tunnel.
    #[arg(long)]
    listen: Option<SocketAddr>,
    /// Serve sample data instead of reading Lifeline. Then no settings are needed.
    #[arg(long, value_enum)]
    sample: Option<Scene>,
    /// The port of each worker that Resurgo's own check connects to, once a second: its SSH server.
    #[arg(long, default_value_t = 22)]
    check_port: u16,
}

/// Returns at Ctrl-C or SIGTERM.
async fn stopped() {
    let mut terminate = signal(SignalKind::terminate()).expect("cannot listen for SIGTERM");
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();
    let args = Args::parse();
    let hub = Hub::new();
    let listen = match args.sample {
        Some(scene) => {
            let began = jiff::Timestamp::now().as_millisecond();
            tokio::spawn(follow(Sample { scene, began }, hub.clone()));
            tracing::info!(?scene, "serving sample data");
            args.listen.unwrap_or_else(|| "127.0.0.1:7600".parse().expect("a valid address"))
        }
        None => {
            let config = Config::read(&args.config)?;
            let listen = match args.listen {
                Some(listen) => listen,
                None => config.status_listen.parse().with_context(|| {
                    format!("status_listen in {} is not an address: {}", args.config.display(), config.status_listen)
                })?,
            };
            let cluster = Virtax::connect(config.watch_port).await.context(
                "cannot connect to virtax. Set VIRTAX_API to its address and VIRTAX_API_KEY to its key, as for \
                 `resurgo status`",
            )?;
            let members = virtax::Client::from_env().await.context("cannot connect to virtax")?;
            let power = Commands(config.power.clone());
            tracing::info!(state = %config.state_dir.display(), strict = config.strict, "reading Lifeline and virtax");
            tokio::spawn(follow(Live::start(cluster, members, power, config, args.check_port), hub.clone()));
            listen
        }
    };
    let listener = tokio::net::TcpListener::bind(listen).await.with_context(|| format!("cannot listen on {listen}"))?;
    tracing::info!(%listen, "the status API listens");
    let closing = hub.clone();
    axum::serve(listener, hub.router())
        .with_graceful_shutdown(async move {
            stopped().await;
            tracing::info!("stopping: closing the event streams. Press Ctrl-C again to quit at once");
            // The server waits for every open connection, and an event stream stays open until it ends.
            closing.close();
            tokio::spawn(async {
                stopped().await;
                std::process::exit(130);
            });
        })
        .await?;
    Ok(())
}
