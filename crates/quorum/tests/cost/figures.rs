//! One measurement: what counts, and what would say nothing.

use resurgo_quorum::history::{Answer, Call};
use resurgo_quorum::run::cost::figures::{Figures, Replies};
use resurgo_quorum::run::cost::measurement::Case;

use crate::{FROM, call, measurement, snapshot};

/// The warm-up is before it, and the clients' last calls end after it.
#[test]
fn only_the_measured_time_counts() {
    let calls = [call(-1, 900), call(0, 4), call(999, 4), call(1_000, 6), call(1_999, 8), call(2_000, 900)];
    let snapshots = [snapshot(-1, 900), snapshot(0, 150), snapshot(1_999, 250), snapshot(2_000, 900)];
    let figures = Figures::new(measurement(Case::With, 8), FROM, &calls, &snapshots).unwrap();
    assert_eq!((figures.writes_per_second, figures.each_second.as_slice()), (2.0, [2, 2].as_slice()));
    assert_eq!(figures.reply_ms, Replies { median: 4.0, p99: 8.0, longest: 8.0 });
    assert_eq!((figures.snapshots, figures.snapshot_ms, figures.not_confirmed), (2, Some(150), 0));
    assert_eq!(figures.about(), "2.0 writes a second, a reply usually after 4.0 ms, 2 snapshots, usually 150 ms each");
}

/// 1 in 100 is slower than the 99th of 100.
#[test]
fn the_slow_replies_are_counted_right() {
    let calls: Vec<_> = (1..=200).map(|took| call(500, took)).collect();
    let figures = Figures::new(measurement(Case::Without, 8), FROM, &calls, &[]).unwrap();
    assert_eq!(figures.reply_ms, Replies { median: 100.0, p99: 198.0, longest: 200.0 });
}

#[test]
fn a_write_that_was_not_confirmed_is_not_throughput() {
    let not = |answer| Call { answer, ..call(500, 4) };
    let calls = [call(500, 4), not(Answer::Failed), not(Answer::Unknown)];
    let figures = Figures::new(measurement(Case::Without, 8), FROM, &calls, &[]).unwrap();
    assert_eq!((figures.writes_per_second, figures.not_confirmed), (0.5, 2));
}

#[test]
fn what_says_nothing_about_its_case_is_refused() {
    let refused = |case, calls: &[_], snapshots: &[_]| {
        Figures::new(measurement(case, 8), FROM, calls, snapshots).unwrap_err().to_string()
    };
    let (good, outside) = ([call(500, 4)], [snapshot(-1, 200), snapshot(2_000, 200)]);
    for case in [Case::With, Case::Strict] {
        let why = "no snapshot was ready in the measured time, so this doesn't show their cost";
        assert_eq!(refused(case, &good, &outside), why);
    }
    let why = "somebody took snapshots, so this isn't the machine alone";
    assert_eq!(refused(Case::Without, &good, &[snapshot(500, 200)]), why);
    assert_eq!(refused(Case::Without, &[call(-1, 4)], &[]), "no write was confirmed in the measured time");
}
