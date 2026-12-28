//! A service's listening socket, which can be closed while the service goes on for the clients it already has.
//!
//! Stopping `axum::serve` itself would not do: it also ends the open connections.

use std::io;
use std::net::SocketAddr;

use axum::serve::Listener;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

pub struct Door {
    address: SocketAddr,
    /// `None` once it is closed.
    open: Option<(TcpListener, oneshot::Receiver<()>)>,
}

impl Door {
    /// Dropping `close`'s other end closes the door.
    pub fn new(listener: TcpListener, close: oneshot::Receiver<()>) -> Self {
        Self { address: listener.local_addr().unwrap(), open: Some((listener, close)) }
    }
}

impl Listener for Door {
    type Io = TcpStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (TcpStream, SocketAddr) {
        if let Some((listener, close)) = &mut self.open {
            tokio::select! {
                client = Listener::accept(listener) => return client,
                _ = close => {}
            }
        }
        self.open = None;
        std::future::pending().await
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        Ok(self.address)
    }
}
