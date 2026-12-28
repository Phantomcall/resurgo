//! Promise 1: what was confirmed before the snapshot is there, and the memory was kept.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::judge::judge;

use crate::run::{failed, garble, lose, normal};

fn said(run: &Evidence) -> String {
    judge(run).bounded_loss.to_string()
}

#[test]
fn a_lost_write_fails() {
    let mut run = normal();
    lose(&mut run, "a", 2);
    assert_eq!(
        said(&run),
        "fail: Lost 1 of the 3 writes confirmed before the snapshot. The first: write 2 of a is missing."
    );
    assert_eq!(failed(&run), ["bounded loss"]);
}

#[test]
fn a_write_with_the_wrong_text_is_lost() {
    let mut run = normal();
    garble(&mut run, "a", 2);
    assert_eq!(
        said(&run),
        "fail: Lost 1 of the 3 writes confirmed before the snapshot. The first: write 2 of a has the wrong text."
    );
    assert_eq!(failed(&run), ["bounded loss"]);
}

/// b's write 2 was confirmed at 110, and the snapshot began at 100. So the snapshot need not hold it.
#[test]
fn a_write_confirmed_after_the_snapshot_may_be_lost() {
    let mut run = normal();
    lose(&mut run, "b", 2);
    assert!(said(&run).starts_with("pass"));
    run.snapshot_ns = Some(110);
    assert!(said(&run).starts_with("pass"), "at the same moment is not before");
    run.snapshot_ns = Some(111);
    assert!(said(&run).starts_with("fail: Lost 1 of the 4 writes"));
}

#[test]
fn a_machine_that_lost_its_memory_fails() {
    let mut run = normal();
    run.started_after = Some("10:05".into());
    let restarted = "fail: The service restarted and lost its memory: started_at was 10:00, and is now 10:05.";
    assert_eq!(said(&run), restarted);
    assert_eq!(failed(&run), ["bounded loss"]);
    // It is proof enough on its own.
    (run.stored, run.snapshot_ns) = (None, None);
    assert_eq!(said(&run), restarted);
}

#[test]
fn too_little_evidence_is_no_pass() {
    let missing = "not_run: started_at is not known from both before and after, so the memory could have been lost.";
    let mut run = normal();
    run.started_before = None;
    assert_eq!(said(&run), missing);
    let mut run = normal();
    run.started_after = None;
    assert_eq!(said(&run), missing);
    let mut run = normal();
    run.snapshot_ns = None;
    assert_eq!(said(&run), "not_run: It is not known when the restored snapshot began.");
    let mut run = normal();
    run.snapshot_ns = Some(15);
    assert_eq!(said(&run), "not_run: No write was confirmed before the snapshot, so none of them could be missing.");
}

/// What is missing elsewhere must not hide a lost write.
#[test]
fn a_lost_write_fails_even_without_the_memory() {
    let mut run = normal();
    lose(&mut run, "a", 2);
    run.started_after = None;
    assert!(said(&run).starts_with("fail: Lost 1"));
}
