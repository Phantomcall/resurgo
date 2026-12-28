//! Promise 4: a good answer of the new copy within 30 seconds of the fault.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::judge::judge;

use crate::run::{at, failed, normal, probed};

fn said(run: &Evidence) -> String {
    judge(run).promises[3].to_string()
}

/// The good run, but the first good answer after the power-off comes at this moment.
fn back_at(end_ns: u64) -> Evidence {
    let mut run = normal();
    run.probes.truncate(4);
    run.probes[3].end_ns = end_ns;
    run
}

/// The fault is at 200, so the limit is at 500.
#[test]
fn a_late_return_fails() {
    assert_eq!(said(&back_at(at(500))), "pass: The first good answer came 30.0 s after the fault.");
    let late = back_at(at(500) + 1);
    assert_eq!(said(&late), "fail: The first good answer came 30.1 s after the fault. The limit is 30.0 s.");
    assert_eq!(failed(&late), ["automatic return"]);
}

/// A slow request may be overtaken by a later one. The first answer counts, not the first request.
#[test]
fn the_first_answer_counts() {
    let mut run = normal();
    run.probes[3].end_ns = at(310);
    assert_eq!(said(&run), "pass: The first good answer came 10.7 s after the fault.");
}

/// The old copy answered at 250 in the good run, and it must not pass for the new one.
#[test]
fn answers_to_requests_from_before_the_power_off_do_not_count() {
    let mut run = normal();
    run.probes.truncate(3);
    run.probes.push(probed((300, 306), Some("10:00")));
    run.probes.push(probed((490, 500), None));
    assert_eq!(said(&run), "fail: There was no good answer within 30.0 s after the fault.");
    assert_eq!(failed(&run), ["automatic return"]);
}

#[test]
fn a_probe_that_stopped_early_is_no_proof() {
    let mut run = normal();
    run.probes.truncate(3);
    run.probes.push(probed((489, 499), None));
    assert_eq!(
        said(&run),
        "not_run: There was no good answer, but the probe stopped 29.9 s after the fault. The limit is 30.0 s."
    );
}

/// Something may answer all the time. Without a power-off, it is the old copy, and nothing came back.
#[test]
fn without_a_power_off_nothing_returned() {
    let mut run = normal();
    run.power_off_ns = None;
    run.probes.push(probed((499, 500), Some("10:00")));
    assert_eq!(said(&run), "fail: The power-off was never confirmed, so no answer is known to come from a new copy.");
}
