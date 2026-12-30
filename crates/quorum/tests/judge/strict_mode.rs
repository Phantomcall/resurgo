//! Promise 5: in strict mode, nothing that was confirmed is lost.

use resurgo_quorum::evidence::{Evidence, Probe};
use resurgo_quorum::history::Answer;
use resurgo_quorum::judge::judge;

use crate::run::{at, failed, garble, lose, normal, probed, strict};

const NOBODY: &str = "not_run: No write reached the old copy after the restored snapshot began, so none was at risk.";
const PASS: &str = "pass: All 6 confirmed writes are there. 2 calls that reached the old copy after the snapshot began \
                    put it to the test.";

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
    let mut run = strict();
    run.snapshot_ns = Some(at(140) + 1);
    assert_eq!(said(&run), NOBODY);
    run.snapshot_ns = Some(at(140));
    assert!(said(&run).starts_with("pass"), "sent at the moment the snapshot began");
    run.probes.retain(|probe| probe.start_ns > at(300));
    assert!(said(&run).starts_with("pass"), "before the fault, the old copy took writes even if no probe says so");
    // After a power cut or a network cut, what was sent after the fault reached no service. So it proves nothing.
    let mut run = strict();
    run.fault_ns = at(120);
    run.probes.retain(|probe| probe.start_ns > at(300));
    assert_eq!(said(&run), NOBODY);

    // Refused, so they never reached the service either.
    let mut run = strict();
    run.calls.iter_mut().filter(|call| call.end_ns == at(304)).for_each(|call| call.answer = Answer::Failed);
    assert_eq!(said(&run), NOBODY);

    let mut run = strict();
    run.calls.iter_mut().filter(|call| call.end_ns < at(200)).for_each(|call| call.answer = Answer::Unknown);
    assert_eq!(said(&run), "not_run: No write was confirmed before the fault, so none could be lost.");
}

/// A proxy that catches up keeps its clients connected during a recovery. A write that was under way then is confirmed by
/// the new copy, so it can't show what happens to one that only the old copy had.
#[test]
fn a_write_that_waited_for_the_new_copy_was_not_at_risk() {
    let mut run = strict();
    run.calls.retain(|call| call.start_ns < at(305));
    for (call, index) in run.calls.iter_mut().filter(|call| call.end_ns == at(304)).zip([5, 6]) {
        call.answer = Answer::Confirmed { index };
    }
    assert_eq!(said(&run), NOBODY);
    // Told before the fault, so only the old copy can have said it.
    run.calls.iter_mut().find(|call| call.end_ns == at(304)).unwrap().end_ns = at(130);
    assert_eq!(said(&run), PASS.replace("2 calls", "1 call"));
}

/// After a pause, the old copy goes on taking writes, and the probe shows until when. On 29 December, the restored
/// snapshot was even newer than the fault, because freezing the program takes a moment.
#[test]
fn what_a_paused_worker_still_took_was_at_risk() {
    let judged = |answers: &[Probe]| {
        let mut run = strict();
        run.fault_ns = at(90);
        run.probes.retain(|probe| probe.start_ns > at(300));
        run.probes.extend_from_slice(answers);
        said(&run)
    };
    assert_eq!(judged(&[]), NOBODY, "nothing shows that it still took any");
    assert_eq!(judged(&[probed((121, 122), Some("10:00"))]), PASS.replace("2 calls", "1 call"));
    assert_eq!(judged(&[probed((250, 251), Some("10:00"))]), PASS);
    assert_eq!(judged(&[probed((250, 251), None)]), NOBODY, "that was no good answer");
    assert_eq!(judged(&[probed((290, 301), Some("10:00"))]), NOBODY, "the new copy may have given that answer");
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
