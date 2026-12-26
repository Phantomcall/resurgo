use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use resurgo_kv_demo::Service;
use tracing_subscriber::EnvFilter;

/// The service that Resurgo protects in tests: numbered writes saved to disk, and a counter held only in memory.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Where to take requests.
    #[arg(long, env = "KV_DEMO_LISTEN", default_value = "0.0.0.0:8080")]
    listen: SocketAddr,
    /// The folder that keeps the writes.
    #[arg(long, env = "KV_DEMO_DATA", default_value = "/var/lib/kv-demo")]
    data: PathBuf,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();
    let args = Args::parse();
    let service = Service::start(&args.data)?;
    let listener = tokio::net::TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("cannot listen on {}", args.listen))?;
    tracing::info!(listen = %args.listen, "taking requests");
    // Every write is on disk before it is answered, so stopping at once loses nothing.
    axum::serve(listener, service.router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
