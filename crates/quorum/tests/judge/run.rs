//! Two good runs to break, and the ways to break them.
//!
//! Both have clients a and b, a snapshot that begins at 100, a fault at 200, and a power-off confirmed at 300.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::history::{Answer, Call};
use resurgo_quorum::judge::{Outcome, judge};
use resurgo_quorum::stored::Stored;

/// A call that began and ended at these times, and was confirmed with this index.
pub fn told(client: &str, seq: u64, (start_ns, end_ns): (u64, u64), index: u64) -> Call {
    Call { client: client.into(), seq, start_ns, end_ns, answer: Answer::Confirmed { index } }
}

fn unanswered(client: &str, seq: u64, (start_ns, end_ns): (u64, u64)) -> Call {
    Call { client: client.into(), seq, start_ns, end_ns, answer: Answer::Unknown }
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
        calls,
        stored,
        fault_ns: 200,
        power_off_ns: Some(300),
        snapshot_ns: Some(100),
        started_before: Some("10:00".into()),
        started_after: Some("10:00".into()),
    }
}

/// The snapshot holds writes 1 and 2 of both clients. Writes 3 and 4 are lost, as promise 1 allows. b's write 4 was
/// confirmed after the fault, because a paused worker's machine goes on. The new copy gives their indexes to the next
/// writes.
pub fn normal() -> Evidence {
    let calls = vec![
        told("a", 1, (10, 20), 0),
        told("b", 1, (12, 22), 1),
        told("a", 2, (30, 40), 2),
        told("b", 2, (90, 110), 3),
        told("a", 3, (120, 130), 4),
        told("b", 3, (140, 150), 5),
        told("a", 4, (160, 170), 6),
        told("b", 4, (210, 220), 7),
        unanswered("a", 5, (180, 304)),
        told("a", 5, (305, 310), 4),
        told("b", 5, (306, 311), 5),
    ];
    run(false, calls, log(&[("a", 1), ("b", 1), ("a", 2), ("b", 2), ("a", 5), ("b", 5)]))
}

/// The proxy held the answers to write 3 of both clients, because the snapshot doesn't hold them. So they were sent
/// again.
pub fn strict() -> Evidence {
    let calls = vec![
        told("a", 1, (10, 20), 0),
        told("b", 1, (12, 22), 1),
        told("a", 2, (30, 40), 2),
        told("b", 2, (90, 110), 3),
        unanswered("a", 3, (120, 304)),
        unanswered("b", 3, (140, 304)),
        told("a", 3, (305, 310), 4),
        told("b", 3, (306, 311), 5),
    ];
    run(true, calls, log(&[("a", 1), ("b", 1), ("a", 2), ("b", 2), ("a", 3), ("b", 3)]))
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
    let verdicts = judge(run);
    let all = [
        ("bounded loss", verdicts.bounded_loss),
        ("no holes", verdicts.no_holes),
        ("strict mode", verdicts.strict_mode),
    ];
    all.into_iter().filter(|(_, verdict)| verdict.outcome == Outcome::Fail).map(|(name, _)| name).collect()
}
