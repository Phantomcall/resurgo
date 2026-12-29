//! The numbers of `quorum cost`, from made-up calls: nothing here needs a cluster, not even a pretend one.

mod figures;
mod saved;
mod series;
mod snapshots;
mod table;

use resurgo_quorum::history::{Answer, Call};
use resurgo_quorum::run::cost::figures::Figures;
use resurgo_quorum::run::cost::measurement::{Case, Measurement};
use resurgo_quorum::run::cost::series::One;
use resurgo_quorum::run::cost::snapshots::Snapshot;

const MS: u64 = 1_000_000;
/// When the measured time begins. It is 2 seconds long.
const FROM: u64 = 1_798_532_442_000 * MS;

fn measurement(case: Case, clients: usize) -> Measurement {
    let new = Measurement::new("r-1".into(), One { round: 1, clients, case }, "332681c0a1b2".into());
    Measurement { measured_ms: 2_000, ..new }
}

/// A write that is confirmed this long after the measured time began, and took this long. In milliseconds.
fn call(end: i64, took: u64) -> Call {
    let end_ns = FROM.checked_add_signed(end * MS as i64).unwrap();
    Call { client: "c1".into(), seq: 1, start_ns: end_ns - took * MS, end_ns, answer: Answer::Confirmed { index: 0 } }
}

fn snapshot(ready: i64, took_ms: u64) -> Snapshot {
    Snapshot { ready_ns: FROM.checked_add_signed(ready * MS as i64).unwrap(), took_ms }
}

/// One that confirmed this many writes in its 2 seconds, each after `took` milliseconds.
fn figures(case: Case, clients: usize, writes: usize, took: u64) -> Figures {
    let calls = vec![call(500, took); writes];
    let snapshots = if case == Case::Without { vec![] } else { vec![snapshot(400, 200)] };
    Figures::new(measurement(case, clients), FROM, &calls, &snapshots).unwrap()
}
