//! Writes straight to the machine, with the real `curl` and the real demo service.

use std::net::{SocketAddr, TcpListener};

use resurgo_quorum::history::Answer;
use resurgo_quorum::stored;
use tokio::runtime::Runtime;

use crate::copy::{self, Copy};
use crate::stand_in::StandIn;

const CLIENT: &str = "r-1-direct";

#[test]
fn a_direct_write_is_in_the_services_log() {
    let (cluster, tokio, files) = (StandIn::new(), Runtime::new().unwrap(), tempfile::tempdir().unwrap());
    let service = Copy::start(files.path(), "127.0.0.1:0");
    let machine: SocketAddr = service.address.parse().unwrap();
    let write = |seq| tokio.block_on(cluster.lab.servers.write(machine, CLIENT, seq, 64)).unwrap();
    let (first, second) = (write(1), write(2));
    assert_eq!((first.client.as_str(), first.seq, first.answer), (CLIENT, 1, Answer::Confirmed { index: 0 }));
    assert_eq!((second.seq, second.answer), (2, Answer::Confirmed { index: 1 }));
    assert!(first.start_ns < first.end_ns && first.end_ns < second.start_ns);
    // An error can hide a write that arrived. The same one again changes nothing.
    assert_eq!(write(2).answer, Answer::Confirmed { index: 1 });

    let log = stored::read("stored.json", 64, &copy::ask(&service.address, "GET /log?from=0", "")).unwrap();
    assert_eq!(log.len(), 2);
    assert!(log.iter().all(|write| write.client == CLIENT && write.intact), "{log:?}");
}

#[test]
fn a_write_that_nobody_took_failed() {
    let (cluster, tokio) = (StandIn::new(), Runtime::new().unwrap());
    let nobody = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let write = || tokio.block_on(cluster.lab.servers.write(nobody, CLIENT, 1, 64));
    assert_eq!(write().unwrap().answer, Answer::Failed);
    // Without ctl-0, nothing was tried. The judge must not take that for a try.
    cluster.write("down", "");
    let said = write().unwrap_err().to_string();
    assert!(said.starts_with("cannot write 1 of r-1-direct straight to 127.0.0.1:"), "{said}");
}
