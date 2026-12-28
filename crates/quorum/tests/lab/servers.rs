//! What Quorum asks the servers themselves.

use crate::stand_in::StandIn;

/// The rest of the list is the kernel's own counters. Each worker also has spare `virtax-vmm` processes, which are not
/// in it.
#[tokio::test]
async fn only_machines_are_counted() {
    let cluster = StandIn::new();
    cluster.write("kvm", "blocked_vcpu\n4711-12\nexits\nhalt-poll\n815-9\n12-\n-7\npf_4k\n");
    assert_eq!(cluster.lab.servers.machines("worker-0").await.unwrap(), 2);
    cluster.write("kvm", "blocked_vcpu\nexits\n");
    assert_eq!(cluster.lab.servers.machines("worker-1").await.unwrap(), 0);
    let calls = cluster.read("calls");
    let asked: Vec<_> = calls.lines().map(|call| call.split("ubuntu@").nth(1).unwrap()).collect();
    assert_eq!(asked, ["10.77.0.20 sudo -n ls /sys/kernel/debug/kvm", "10.77.0.21 sudo -n ls /sys/kernel/debug/kvm"]);
}

/// "None" would say that the old copy is gone.
#[tokio::test]
async fn a_worker_that_does_not_say_is_not_one_without_machines() {
    let cluster = StandIn::new();
    let said = cluster.lab.servers.machines("worker-0").await.unwrap_err().to_string();
    assert!(said.starts_with("`list the machines in worker-0's kernel` failed with code 1"), "{said}");
    cluster.write("down", "");
    let said = cluster.lab.servers.machines("worker-0").await.unwrap_err().to_string();
    assert!(said.contains("failed with code 255: ssh: connect to host"), "{said}");
    let said = cluster.lab.servers.machines("worker-7").await.unwrap_err().to_string();
    assert_eq!(said, "there is no server called worker-7");
}

/// The server is this computer here, so there is no difference. What is measured has to say so.
#[tokio::test]
async fn a_clock_is_measured() {
    let cluster = StandIn::new();
    let clock = cluster.lab.servers.clock("ctl-0").await.unwrap();
    assert!(clock.ahead_ns.unsigned_abs() <= clock.within_ns, "{clock:?}");
    assert!((1..100_000_000).contains(&clock.within_ns), "{clock:?}");
    cluster.write("down", "");
    let said = format!("{:#}", cluster.lab.servers.clock("ctl-0").await.unwrap_err());
    assert!(said.starts_with("cannot measure ctl-0's clock: "), "{said}");
}
