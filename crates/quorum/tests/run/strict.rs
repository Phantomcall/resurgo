//! Runs in strict mode: the clients write through the strict proxy, and nothing that was confirmed may be lost.

use std::future::pending;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::time::{Duration, Instant};

use resurgo_quorum::judge::Outcome::{Fail, Pass};
use resurgo_quorum::keep::{Folder, load};

use crate::cluster::{Cluster, Flaw, RUN};
use crate::judged::outcomes;

fn strict(flaw: Flaw) -> Cluster {
    let mut cluster = Cluster::new(flaw);
    cluster.plan = Cluster::strict_plan();
    cluster
}

#[test]
fn a_good_recovery_keeps_all_five() {
    let cluster = strict(Flaw::None);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass; 5], "{judged:#?}");
    assert!(judged.passed, "{judged:#?}");
    assert_eq!(judged.numbers.data_lost_ms, Some(0));
    assert!(judged.numbers.writes_confirmed > 50, "{judged:#?}");
    cluster.assert_clean();

    // The probe goes past the proxy. So it knows that the service is back at most one question after the first write is
    // confirmed. It asks every 200 milliseconds, and waits up to a second for an answer.
    let (answer, write) = (judged.numbers.first_good_answer_ms, judged.numbers.first_confirmed_write_ms);
    assert!(answer.unwrap() < write.unwrap() + 1_200, "{judged:#?}");
    let evidence = load(&cluster.saved()).unwrap().evidence;
    let slowest = evidence.probes.iter().filter(|probe| probe.started_at.is_some());
    let slowest = slowest.map(|probe| probe.end_ns - probe.start_ns).max().unwrap() / 1_000_000;
    assert!(slowest < 300, "the probe waited {slowest} ms for an answer, as if the proxy held it");
    // Lifeline's log is there in every run, and this one only here.
    assert!(cluster.saved().read(Folder::PROXY_LOG).unwrap().is_some());

    let freeze = resurgo_report::CODE_FREEZE.parse().unwrap();
    let screen = resurgo_report::one(&cluster.quorum.root, RUN, freeze).unwrap().screen(false);
    assert!(screen.contains("in strict mode") && screen.contains("No confirmed write was lost."), "{screen}");
}

/// Otherwise promise 5 would only show that we don't look.
#[test]
fn a_proxy_that_holds_nothing_is_found_out() {
    let cluster = strict(Flaw::ProxyHoldsNothing);
    let judged = cluster.run().unwrap();
    assert_eq!(outcomes(&judged), [Pass, Pass, Pass, Pass, Fail], "{judged:#?}");
    assert!(!judged.passed);
    cluster.assert_clean();
}

/// Then nobody could write, and cutting the power would show nothing. The reason also shows that nobody waited for a
/// program that had ended.
#[test]
fn without_its_proxy_a_run_breaks_off() {
    let cluster = strict(Flaw::ProxyDoesNotStart);
    let said = format!("{:#}", cluster.run().unwrap_err());
    let log = cluster.saved().path(Folder::PROXY_LOG);
    let why = format!("see {}: the strict proxy ended by itself (exit status: 1)", log.display());
    assert_eq!(said, format!("run {RUN} broke off, so it has no verdict: {why}"));
    assert_eq!(cluster.saved().read(Folder::PROXY_LOG).unwrap().unwrap(), "error: cannot listen\n");
    assert_eq!(cluster.now().cut_ns, 0);
    cluster.assert_clean();
}

/// It would be in the next run's way.
#[test]
fn the_proxy_does_not_outlive_the_run() {
    let cluster = strict(Flaw::None);
    let (now, clients) = (cluster.now.clone(), cluster.quorum.proxy.clients);
    let protected = async move {
        while now.lock().unwrap().count < 2 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert!(TcpStream::connect(clients).is_ok());
    };
    assert!(cluster.end(protected).unwrap().verdict.is_err());
    let began = Instant::now();
    while TcpStream::connect(clients).is_ok() {
        assert!(began.elapsed() < Duration::from_secs(5), "it still runs");
        std::thread::sleep(Duration::from_millis(10));
    }
    cluster.assert_clean();
}

/// The clients would write through whatever that is.
#[test]
fn a_port_that_is_taken_is_named() {
    let mut cluster = strict(Flaw::None);
    let taken = [cluster.quorum.proxy.clients, cluster.quorum.proxy.control];
    let _listeners = taken.map(|address| TcpListener::bind(address).unwrap());
    let said = cluster.end(pending()).err().unwrap().to_string();
    let line = |address: SocketAddr| {
        let what = format!("- the strict proxy can't listen on {address}: Address already in use (os error 98)");
        format!("{what}\n  Next: stop what listens there. This shows it: ss -ltnp 'sport = :{}'", address.port())
    };
    let expected = format!("the cluster isn't ready for a run:\n{}\n{}", line(taken[0]), line(taken[1]));
    assert_eq!(said, expected);
    assert!(!cluster.quorum.root.exists(), "a folder was made for a run that never began");
    // A normal run doesn't need them. It is stopped at once, because only whether it begins is of interest.
    cluster.plan = Cluster::plan();
    assert!(cluster.end(std::future::ready(())).is_ok());
}
