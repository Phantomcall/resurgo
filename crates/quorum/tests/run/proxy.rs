//! The strict proxy, with the real one's own code. But it can be broken on purpose.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use resurgo_proxy::{Limits, Proxy, Settings};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;
use tokio::time::sleep;

use crate::cluster::Flaw;

/// Works until the process with this number ends. `words` are what that program was started with.
pub fn start(flaw: Flaw, process: &str, words: &[&str]) {
    let process = Path::new("/proc").join(process);
    let after = |flag: &str| words[words.iter().position(|word| *word == flag).unwrap() + 1].to_owned();
    let (clients, control) = (after("--listen"), after("--control"));
    let settings = Settings {
        target: format!("http://{}", after("--target")),
        service_timeout: Duration::from_secs(10),
        // Broken on purpose, it answers at once as if it held nothing, and does not catch up either.
        hold: flaw == Flaw::ProxyHoldsNothing,
        limits: Limits::default(),
    };
    let proxy = Proxy::new(settings).unwrap();
    std::thread::spawn(move || {
        Runtime::new().unwrap().block_on(async {
            tokio::select! {
                () = serve(&clients, proxy.clone().clients()) => {}
                () = serve(&control, proxy.clone().control()) => {}
                () = let_everything_go(proxy), if flaw == Flaw::ProxyHoldsNothing => {}
                () = async { while process.exists() { sleep(Duration::from_millis(10)).await } } => {}
            }
        });
    });
}

async fn serve(address: &str, router: Router) {
    axum::serve(TcpListener::bind(address).await.unwrap(), router).await.unwrap();
}

/// As if a snapshot was ready at every moment.
async fn let_everything_go(proxy: Arc<Proxy>) {
    let holds = proxy.holds().unwrap();
    // Far above the numbers that Lifeline gives.
    for number in u64::MAX / 2..u64::MAX {
        holds.starting(number);
        holds.ready(number);
        sleep(Duration::from_millis(1)).await;
    }
}
