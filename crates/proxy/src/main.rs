use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use resurgo_proxy::{Proxy, Settings};
use tracing_subscriber::EnvFilter;

/// Strict mode: holds every reply of the protected service until a ready snapshot covers it.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// The service's public port, such as 10.77.0.100:30001 or http://10.77.0.100:30001.
    #[arg(long)]
    target: String,
    /// Where clients connect.
    #[arg(long, default_value = "0.0.0.0:7701")]
    listen: SocketAddr,
    /// Where Lifeline connects: `proxy` in resurgo.toml. Keep it on 127.0.0.1.
    #[arg(long, default_value = "127.0.0.1:7700")]
    control: SocketAddr,
    /// How long the service may take to answer.
    #[arg(long, default_value = "10s", value_parser = humantime::parse_duration)]
    service_timeout: Duration,
    /// How long a reply may wait for a snapshot. Longer than a recovery, which drops it anyway.
    #[arg(long, default_value = "120s", value_parser = humantime::parse_duration)]
    hold_limit: Duration,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")))
        .init();
    let args = Args::parse();
    let target = if args.target.contains("://") { args.target } else { format!("http://{}", args.target) };
    let proxy = Proxy::new(Settings {
        target: target.clone(),
        service_timeout: args.service_timeout,
        hold_limit: args.hold_limit,
    })?;
    let clients = tokio::net::TcpListener::bind(args.listen)
        .await
        .with_context(|| format!("cannot listen on {}", args.listen))?;
    let control = tokio::net::TcpListener::bind(args.control)
        .await
        .with_context(|| format!("cannot listen on {}", args.control))?;
    tracing::info!(clients = %args.listen, control = %args.control, %target, "holding replies until a snapshot covers them");
    let stop = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    // Held replies are only in memory. If the proxy stops, their clients get no confirmation and retry.
    tokio::select! {
        served = axum::serve(clients, proxy.clone().clients()).into_future() => served?,
        served = axum::serve(control, proxy.control()).into_future() => served?,
        () = stop => {}
    }
    Ok(())
}
