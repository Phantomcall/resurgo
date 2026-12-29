//! Promise 3: after the power-off, only the new copy takes writes.

use resurgo_quorum::evidence::{Evidence, Returned};
use resurgo_quorum::history::Answer;
use resurgo_quorum::judge::judge;

use crate::run::{at, call, failed, garble, lose, normal, strict};

fn said(run: &Evidence) -> String {
    judge(run).promises[2].to_string()
}

/// The client was told that its write is saved, but the new copy never got it. So somebody else said so.
#[test]
fn a_write_that_another_copy_took_fails() {
    let mut run = normal();
    lose(&mut run, "a", 5);
    assert_eq!(
        said(&run),
        "fail: Another copy took a write after the power-off: write 5 of a is missing in the new copy, although it was \
         confirmed."
    );
    assert_eq!(failed(&run), ["one copy"]);
}

#[test]
fn a_direct_write_that_the_old_copy_took_fails() {
    let mut run = normal();
    lose(&mut run, "d", 2);
    assert!(said(&run).starts_with("fail: Another copy took a write after the power-off: write 2 of d is missing"));
    assert_eq!(failed(&run), ["one copy"]);
}

/// Silence and a refusal are both good. What counts is that nobody took the write.
#[test]
fn an_old_address_that_gives_no_answer_passes() {
    for answer in [Answer::Unknown, Answer::Failed] {
        let mut run = normal();
        lose(&mut run, "d", 2);
        run.direct[1] = call("d", 2, (510, 520), answer);
        assert!(said(&run).starts_with("pass"), "{answer:?}");
        assert!(judge(&run).passed);
    }
}

#[test]
fn an_old_copy_that_runs_again_fails() {
    let mut run = normal();
    run.returned = Some(Returned { back_ns: at(500), machines: 1, copies: Some(1) });
    let two = "fail: The old worker came back running 1 machine, so there is more than one copy.";
    assert_eq!(said(&run), two);
    assert_eq!(failed(&run), ["one copy"]);
    // It is proof enough on its own.
    run.stored = None;
    assert_eq!(said(&run), two);
}

/// Such as two new ones, on the worker that never failed. Runs from before 29 December didn't count them.
#[test]
fn a_second_new_copy_fails() {
    let with = |copies| {
        let mut run = normal();
        run.returned = Some(Returned { back_ns: at(500), machines: 0, copies });
        run
    };
    assert_eq!(said(&with(Some(2))), "fail: 2 copies of the machine run.");
    assert_eq!(failed(&with(Some(2))), ["one copy"]);
    assert_eq!(said(&with(None)), said(&normal()));
}

/// After a network cut or a pause, somebody has to turn the old worker off. If nobody did, its machine is no second copy
/// by itself. It is one as soon as a snapshot was restored.
#[test]
fn an_old_copy_that_never_ended_counts_once_there_is_a_new_one() {
    let mut run = normal();
    (run.power_off_ns, run.returned) = (None, Some(Returned { back_ns: at(500), machines: 1, copies: Some(1) }));
    let two = "fail: The old worker still runs 1 machine, but a new copy was started. Its power was never off.";
    assert_eq!(said(&run), two);
    run.snapshot_ns = None;
    assert_eq!(said(&run), "not_run: The power-off was never confirmed, so nothing shows when the old copy ended.");
}

/// Nothing is lost by it in strict mode, so no other promise is broken.
#[test]
fn a_new_copy_that_starts_before_the_old_one_ends_fails() {
    for mut run in [normal(), strict()] {
        run.restoring_ns = Some(at(290));
        let two =
            "fail: Lifeline started a new copy while the old worker was on, and for at least 500 ms both could run.";
        assert_eq!(said(&run), two);
        assert_eq!(failed(&run), ["one copy"]);
        // Nobody saw the end of the old worker. That changes nothing.
        assert_eq!(said(&Evidence { power_off_ns: None, ..run.clone() }), two);
        // Between the last moment at which it was on and the first at which it was off, nobody knows.
        for restoring_ns in [Some(at(295)), Some(at(299)), None] {
            assert!(judge(&Evidence { restoring_ns, ..run.clone() }).passed);
        }
    }
}

/// A write that was sent before the power-off may have been the old copy's last one. Its loss is no second copy.
#[test]
fn only_writes_sent_after_the_power_off_count() {
    let mut run = normal();
    lose(&mut run, "a", 5);
    run.power_off_ns = Some(at(305));
    assert!(said(&run).starts_with("pass"), "at the same moment is not after");
    run.power_off_ns = Some(at(305) - 1);
    assert!(said(&run).starts_with("fail"));
}

/// The new copy has the write, so it was no other copy. The text is `strange`.
#[test]
fn a_wrong_text_is_no_second_copy() {
    let mut run = normal();
    garble(&mut run, "a", 5);
    assert_eq!(failed(&run), [""; 0]);
}

#[test]
fn too_little_evidence_is_no_pass() {
    let mut run = normal();
    run.power_off_ns = None;
    assert_eq!(said(&run), "not_run: The power-off was never confirmed, so nothing shows when the old copy ended.");
    let mut run = normal();
    run.calls.retain(|call| call.end_ns < at(310));
    assert_eq!(
        said(&run),
        "not_run: No write was confirmed after the power-off, so nothing shows that a new copy takes any."
    );
    let mut run = normal();
    run.returned = None;
    assert_eq!(
        said(&run),
        "not_run: The old worker was never on again, so nothing shows that the old copy stays away."
    );
    let mut run = normal();
    run.direct.remove(0);
    assert_eq!(
        said(&run),
        "not_run: No direct write reached the old copy before the fault, so a later one proves nothing."
    );
    // Sent after the power-off, but before the old worker was back. There was nobody to take it.
    let mut run = normal();
    run.returned = Some(Returned { back_ns: at(510), machines: 0, copies: Some(1) });
    assert_eq!(said(&run), "not_run: Nobody tried to write straight to the old copy after its worker was back.");
}

/// The new copy took writes, so it runs somewhere. A count that doesn't see it could miss an old one just as well.
#[test]
fn a_count_that_misses_the_new_copy_is_no_proof() {
    let mut run = normal();
    run.returned = Some(Returned { back_ns: at(500), machines: 0, copies: Some(0) });
    let nothing =
        "not_run: Neither worker runs a copy, not even the new one that took writes. So the count proves nothing.";
    assert_eq!(said(&run), nothing);
    assert!(!judge(&run).passed);
    // What shows that there were two still counts.
    lose(&mut run, "a", 5);
    assert_eq!(failed(&run), ["one copy"]);
}
