//! Two good runs to break, and the ways to break them.
//!
//! Times are in tenths of a second. Clients a and b write, and d writes straight to the old copy's address. The
//! snapshot begins at 100, the fault is at 200, the power-off is confirmed at 300, and the old worker is back at 500.

use resurgo_quorum::evidence::{Evidence, Probe, Returned};
use resurgo_quorum::history::{Answer, Call};
use resurgo_quorum::judge::{Outcome, judge};
use resurgo_quorum::stored::Stored;

const NAMES: [&str; 5] = ["bounded loss", "no holes", "one copy", "automatic return", "strict mode"];

/// A moment, in nanoseconds as the evidence has it.
pub fn at(tenths: u64) -> u64 {
    tenths * 100_000_000
}

pub fn call(client: &str, seq: u64, (start, end): (u64, u64), answer: Answer) -> Call {
    Call { client: client.into(), seq, start_ns: at(start), end_ns: at(end), answer }
}

/// A call that was confirmed with this index.
pub fn told(client: &str, seq: u64, times: (u64, u64), index: u64) -> Call {
    call(client, seq, times, Answer::Confirmed { index })
}

pub fn probed((start, end): (u64, u64), started_at: Option<&str>) -> Probe {
    Probe { start_ns: at(start), end_ns: at(end), started_at: started_at.map(Into::into) }
}

/// The log of a service that has these writes, in this order.
pub fn log(writes: &[(&str, u64)]) -> Option<Vec<Stored>> {
    let write =
        |(index, &(client, seq)): (u64, &(&str, u64))| Stored { index, client: client.into(), seq, intact: true };
    Some((0..).zip(writes).map(write).collect())
}

fn run(strict: bool, calls: Vec<Call>, stored: Option<Vec<Stored>>) -> Evidence {
    Evidence {
        strict,
        fault_ns: at(200),
        power_off_ns: Some(at(300)),
        still_on_ns: Some(at(295)),
        // As in the real recovery that `tests/keep` saves with this run.
        restoring_ns: Some(29_852_979_473),
        snapshot_ns: Some(at(100)),
        returned: Some(Returned { back_ns: at(500), machines: 0, copies: Some(1) }),
        called_off: false,
        helped: false,
        calls,
        // The second one was accepted by the new copy, because it has the old one's address.
        direct: vec![told("d", 1, (25, 26), 2), told("d", 2, (510, 511), 7)],
        // The old copy still answers at 250, after the fault. That is no return.
        probes: vec![
            probed((195, 196), Some("10:00")),
            probed((250, 251), Some("10:00")),
            probed((290, 300), None),
            probed((301, 306), Some("10:00")),
            probed((303, 307), Some("10:00")),
        ],
        stored,
    }
}

/// The snapshot holds writes 1 and 2 of both clients. Writes 3 and 4 are lost, as promise 1 allows. b's write 4 was
/// confirmed after the fault, because a paused worker's machine goes on. The new copy gives their indexes to the next
/// writes.
pub fn normal() -> Evidence {
    let calls = vec![
        told("a", 1, (10, 20), 0),
        told("b", 1, (12, 22), 1),
        told("a", 2, (30, 40), 3),
        told("b", 2, (90, 110), 4),
        told("a", 3, (120, 130), 5),
        told("b", 3, (140, 150), 6),
        told("a", 4, (160, 170), 7),
        told("b", 4, (210, 220), 8),
        call("a", 5, (180, 304), Answer::Unknown),
        told("a", 5, (305, 310), 5),
        told("b", 5, (306, 311), 6),
    ];
    run(false, calls, log(&[("a", 1), ("b", 1), ("d", 1), ("a", 2), ("b", 2), ("a", 5), ("b", 5), ("d", 2)]))
}

/// The proxy held the answers to write 3 of both clients, because the snapshot doesn't hold them. So they were sent
/// again.
pub fn strict() -> Evidence {
    let calls = vec![
        told("a", 1, (10, 20), 0),
        told("b", 1, (12, 22), 1),
        told("a", 2, (30, 40), 3),
        told("b", 2, (90, 110), 4),
        call("a", 3, (120, 304), Answer::Unknown),
        call("b", 3, (140, 304), Answer::Unknown),
        told("a", 3, (305, 310), 5),
        told("b", 3, (306, 311), 6),
    ];
    run(true, calls, log(&[("a", 1), ("b", 1), ("d", 1), ("a", 2), ("b", 2), ("a", 3), ("b", 3), ("d", 2)]))
}

/// The service no longer has this write.
pub fn lose(run: &mut Evidence, client: &str, seq: u64) {
    let stored = run.stored.as_mut().unwrap();
    let had = stored.len();
    stored.retain(|write| (write.client.as_str(), write.seq) != (client, seq));
    assert_eq!(stored.len(), had - 1, "the test changed nothing");
}

/// The service still has this write, but with another text.
pub fn garble(run: &mut Evidence, client: &str, seq: u64) {
    let mut writes = run.stored.as_mut().unwrap().iter_mut();
    writes.find(|write| (write.client.as_str(), write.seq) == (client, seq)).unwrap().intact = false;
}

/// The promises that this run broke.
pub fn failed(run: &Evidence) -> Vec<&'static str> {
    let promises = judge(run).promises;
    NAMES
        .into_iter()
        .zip(promises)
        .filter(|(_, verdict)| verdict.outcome == Outcome::Fail)
        .map(|(name, _)| name)
        .collect()
}
