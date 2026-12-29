//! Judges made-up runs: good ones, and ones that are broken in one way each. A broken run has to fail the promise that
//! it breaks, and no other.

mod automatic_return;
mod bounded_loss;
mod called_off;
mod late_attempt;
mod no_holes;
mod numbers;
mod one_copy;
mod run;
mod strange;
mod strict_mode;

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::judge::{Numbers, judge};
use run::{at, failed, garble, normal, strict};

#[test]
fn a_good_run_passes() {
    let judged = judge(&normal());
    assert_eq!(
        judged.promises.map(|verdict| verdict.to_string()),
        [
            "pass: All 3 writes confirmed before the snapshot are there, and the memory was kept.",
            "pass: 4 writes of the old copy survived, each with all the earlier ones of its client.",
            "pass: The new copy has all 2 writes confirmed after the power-off. The old worker came back without a machine, \
             and no other copy took 1 write sent to the old address.",
            "pass: The first good answer came 10.6 s after the fault.",
            "not_run: Strict mode was off.",
        ]
    );
    assert_eq!(judged.strange, [""; 0]);
    assert!(judged.passed);
}

#[test]
fn a_good_strict_run_passes() {
    let judged = judge(&strict());
    assert_eq!(
        judged.promises[4].to_string(),
        "pass: All 6 confirmed writes are there. 2 calls that reached the old copy after the snapshot began put it to the test."
    );
    assert!(judged.passed);
}

/// Without the service's log, nothing is known about the writes. That must never look like "nothing is lost".
#[test]
fn without_the_log_no_promise_about_writes_passes() {
    let mut run = strict();
    run.stored = None;
    let judged = judge(&run);
    for promise in [0, 1, 2, 4] {
        assert_eq!(
            judged.promises[promise].to_string(),
            "not_run: The service's log could not be read, so nothing shows which writes it still has."
        );
    }
    assert!(!judged.passed);
}

/// An empty log is something else: the service was asked, and it has nothing.
#[test]
fn an_empty_log_has_lost_everything() {
    let mut run = strict();
    run.stored = Some(vec![]);
    assert_eq!(failed(&run), ["bounded loss", "one copy", "strict mode"]);
}

/// One promise that was not checked is enough. Promise 5 counts only in strict mode.
#[test]
fn a_run_with_an_unchecked_promise_does_not_pass() {
    let mut run = normal();
    run.returned = None;
    assert_eq!(failed(&run), [""; 0]);
    assert!(!judge(&run).passed);

    let mut run = strict();
    run.calls.retain(|call| call.end_ns != run::at(304));
    assert!(judge(&run).promises[4].to_string().starts_with("not_run"));
    assert!(!judge(&run).passed);
}

/// A recovery that never happened leaves nothing but the times before the fault.
#[test]
fn a_run_without_evidence_does_not_pass() {
    let mut run = normal();
    (run.power_off_ns, run.snapshot_ns, run.returned, run.stored) = (None, None, None, None);
    (run.calls, run.direct, run.probes) = (vec![], vec![], vec![]);
    let judged = judge(&run);
    assert!(judged.promises.iter().all(|verdict| verdict.to_string().starts_with("not_run")));
    assert!(!judged.passed);
}

/// Our own record is wrong then. A power-off that is noted just before the fault would turn an answer of the old copy
/// into a return after 0.0 seconds.
#[test]
fn times_that_contradict_each_other_prove_nothing() {
    type Mistake = fn(&mut Evidence);
    let mistakes: [(&str, Mistake); 3] = [
        ("the power-off is before the fault", |run| run.power_off_ns = Some(at(200) - 1)),
        ("the restored snapshot began after the power-off", |run| run.snapshot_ns = Some(at(300) + 1)),
        ("the old worker was back before its power-off", |run| run.returned.as_mut().unwrap().back_ns = at(300) - 1),
    ];
    for (what, make) in mistakes {
        let mut run = normal();
        make(&mut run);
        garble(&mut run, "a", 5);
        let judged = judge(&run);
        assert_eq!(judged.strange.len(), 1, "what is strange is still worth knowing");
        let said = format!("not_run: The times contradict each other: {what}.");
        assert!(judged.promises.iter().all(|promise| promise.to_string() == said), "{judged:#?}");
        assert!(!judged.passed);
        let nothing = Numbers {
            first_good_answer_ms: None,
            first_confirmed_write_ms: None,
            data_lost_ms: None,
            writes_confirmed: 10,
        };
        assert_eq!(judged.numbers, nothing);
    }
    // At the same moment is possible: Quorum cuts the power itself.
    let mut run = normal();
    run.fault_ns = at(300);
    assert!(judge(&run).passed, "{:#?}", judge(&run));
}
