//! Runs the strict proxy, which is tested too, as its own program. In strict mode the clients write through it. It
//! remembers what came after the last snapshots, and tells a new copy all of that again.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use tokio::net::TcpStream;
use tokio::process::Command;

use super::program::Program;
use crate::keep::Folder;
use crate::run::wait::until;

/// For starting. It needs a few milliseconds.
const LIMIT: Duration = Duration::from_secs(10);

/// Which program it is, and where it listens.
#[derive(Clone, Debug)]
pub struct ProxyPlace {
    pub program: PathBuf,
    /// Where the clients connect.
    pub clients: SocketAddr,
    /// Where Lifeline connects.
    pub control: SocketAddr,
}

pub struct Proxy(Program);

impl Proxy {
    /// Starts it in front of `service`, such as 10.77.0.100:30001, and waits until it listens.
    pub async fn start(place: &ProxyPlace, service: &str, folder: &Folder) -> Result<Self> {
        let mut command = Command::new(&place.program);
        let (clients, control) = (place.clients.to_string(), place.control.to_string());
        command.args(["--target", service, "--listen", &clients, "--control", &control]);
        // With this, it says when it let which replies go. If a write is lost, that shows why.
        command.env("RUST_LOG", "resurgo_proxy=debug").env("NO_COLOR", "1");
        // `quorum clean` finds out by this whose proxy it is.
        command.current_dir(folder.path(""));
        let mut program = Program::start("the strict proxy", command, folder.lines(Folder::PROXY_LOG)?)?;
        let listens = async || {
            TcpStream::connect(place.clients).await?;
            TcpStream::connect(place.control).await?;
            Ok(Some(()))
        };
        tokio::select! {
            listening = until("the strict proxy to listen", LIMIT, listens) => listening?,
            error = program.breaks_off() => return Err(error),
        }
        Ok(Self(program))
    }

    /// An error says what was wrong with it, such as that it had ended by itself.
    pub async fn stop(self, limit: Duration) -> Result<()> {
        self.0.stop(limit).await
    }
}
