//! Promise 5: in strict mode, nothing that was confirmed is lost.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::history::Answer;
use resurgo_quorum::judge::judge;

use crate::run::{at, failed, garble, lose, normal, strict};

fn said(run: &Evidence) -> String {
    judge(run).promises[4].to_string()
}

/// Confirmed after the snapshot began, so promise 1 allows its loss. Strict mode does not.
#[test]
fn a_lost_write_fails() {
    let mut run = strict();
    lose(&mut run, "b", 2);
    assert_eq!(said(&run), "fail: Lost 1 of the 6 confirmed writes. The first: write 2 of b is missing.");
    assert_eq!(failed(&run), ["strict mode"]);
}

#[test]
fn a_write_with_the_wrong_text_is_lost() {
    let mut run = strict();
    garble(&mut run, "b", 2);
    assert_eq!(said(&run), "fail: Lost 1 of the 6 confirmed writes. The first: write 2 of b has the wrong text.");
}

#[test]
fn a_write_of_the_new_copy_counts_too() {
    let mut run = strict();
    lose(&mut run, "a", 3);
    assert_eq!(said(&run), "fail: Lost 1 of the 6 confirmed writes. The first: write 3 of a is missing.");
}

/// The normal run is what a proxy that holds nothing back would give: the clients were told too early.
#[test]
fn a_proxy_that_holds_nothing_back_fails() {
    let mut run = normal();
    run.strict = true;
    assert_eq!(said(&run), "fail: Lost 4 of the 10 confirmed writes. The first: write 3 of a is missing.");
    assert_eq!(failed(&run), ["strict mode"]);
}

/// These runs lost nothing, but a broken proxy would have lost nothing either.
#[test]
fn a_run_that_could_not_fail_is_no_pass() {
    let nobody = "not_run: No write was sent between the restored snapshot and the fault, so none was at risk.";
    let mut run = strict();
    run.snapshot_ns = Some(at(140) + 1);
    assert_eq!(said(&run), nobody);
    run.snapshot_ns = Some(at(140));
    assert!(said(&run).starts_with("pass"), "sent at the moment the snapshot began");
    // What was sent after the fault reached no service, so it proves nothing.
    let mut run = strict();
    run.fault_ns = at(120);
    assert_eq!(said(&run), nobody);

    // Refused, so they never reached the service either.
    let mut run = strict();
    run.calls.iter_mut().filter(|call| call.end_ns == at(304)).for_each(|call| call.answer = Answer::Failed);
    assert_eq!(said(&run), nobody);

    let mut run = strict();
    run.calls.iter_mut().filter(|call| call.end_ns < at(200)).for_each(|call| call.answer = Answer::Unknown);
    assert_eq!(said(&run), "not_run: No write was confirmed before the fault, so none could be lost.");
}

#[test]
fn too_little_evidence_is_no_pass() {
    let mut run = strict();
    run.snapshot_ns = None;
    assert_eq!(
        said(&run),
        "not_run: It is not known when the restored snapshot began, so nothing shows that a write was at risk."
    );
    // A lost write is proof enough on its own.
    lose(&mut run, "b", 2);
    assert!(said(&run).starts_with("fail"));
}
