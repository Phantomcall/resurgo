use std::net::SocketAddr;

use anyhow::{Context, Result, bail};
use clap::Parser;
use resurgo_api::sample::{Sample, Scene};
use resurgo_api::{Hub, follow};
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
    axum::serve(listener, hub.router())
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await?;
    Ok(())
}
