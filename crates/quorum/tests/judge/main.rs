//! Judges made-up runs: good ones, and ones that are broken in one way each. A broken run has to fail the promise that
//! it breaks, and no other.

mod bounded_loss;
mod no_holes;
mod run;
mod strict_mode;

use resurgo_quorum::judge::judge;
use run::{failed, normal, strict};

#[test]
fn a_good_run_passes() {
    let verdicts = judge(&normal());
    assert_eq!(
        verdicts.bounded_loss.to_string(),
        "pass: All 3 writes confirmed before the snapshot are there, and the memory was kept."
    );
    assert_eq!(
        verdicts.no_holes.to_string(),
        "pass: 2 writes of the old copy survived with every earlier write of their client."
    );
    assert_eq!(verdicts.strict_mode.to_string(), "not_run: Strict mode was off.");
}

#[test]
fn a_good_strict_run_passes() {
    let verdicts = judge(&strict());
    assert_eq!(
        verdicts.strict_mode.to_string(),
        "pass: All 6 confirmed writes are there. 2 calls between the snapshot and the fault put it to the test."
    );
    assert_eq!(failed(&strict()), [""; 0]);
}

/// Without the service's log, nothing is known about the writes. That must never look like "nothing is lost".
#[test]
fn without_the_log_no_promise_about_writes_passes() {
    let mut run = strict();
    run.stored = None;
    let verdicts = judge(&run);
    for verdict in [verdicts.bounded_loss, verdicts.no_holes, verdicts.strict_mode] {
        assert_eq!(
            verdict.to_string(),
            "not_run: The service's log could not be read, so nothing shows which writes it still has."
        );
    }
}

/// An empty log is something else: the service was asked, and it has nothing.
#[test]
fn an_empty_log_has_lost_everything() {
    let mut run = strict();
    run.stored = Some(vec![]);
    assert_eq!(failed(&run), ["bounded loss", "strict mode"]);
}
