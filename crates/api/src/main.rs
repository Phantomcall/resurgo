use std::net::SocketAddr;

use anyhow::{Context, Result, bail};
use clap::Parser;
use resurgo_api::sample::{Sample, Scene};
use resurgo_api::{Hub, follow};
use tokio::signal::unix::{SignalKind, signal};
use tracing_subscriber::EnvFilter;

/// The status API that the control room reads.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Where to listen. Keep it on 127.0.0.1 and open the control room through an SSH tunnel.
    #[arg(long, default_value = "127.0.0.1:7600")]
    listen: SocketAddr,
    /// Serve sample data instead of reading Lifeline.
    #[arg(long, value_enum)]
    sample: Option<Scene>,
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
    let Some(scene) = args.sample else {
        bail!("reading Lifeline isn't built yet. Run with --sample cut, --sample stuck or --sample calm");
    };
    let hub = Hub::new();
    let began = jiff::Timestamp::now().as_millisecond();
    tokio::spawn(follow(Sample { scene, began }, hub.clone()));
    let listener = tokio::net::TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("cannot listen on {}", args.listen))?;
    tracing::info!(listen = %args.listen, ?scene, "serving sample data");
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
