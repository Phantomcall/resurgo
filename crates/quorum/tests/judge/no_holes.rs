//! Promise 2: no write survived while an earlier one of the same client was lost.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::judge::judge;

use crate::run::{at, failed, garble, log, lose, normal, told};

fn said(run: &Evidence) -> String {
    judge(run).promises[1].to_string()
}

/// a's write 3 is gone, but its write 4 is there. The snapshot need not hold either, so promise 1 is kept.
#[test]
fn a_hole_fails() {
    let mut run = normal();
    run.stored = log(&[("a", 1), ("b", 1), ("a", 2), ("b", 2), ("a", 4), ("a", 5), ("b", 5), ("d", 2)]);
    assert_eq!(said(&run), "fail: A hole: write 3 of a is missing, but its later write 4 is there.");
    assert_eq!(failed(&run), ["no holes"]);
}

/// The message names the first write that is gone, and a text that is wrong makes a hole too.
#[test]
fn a_wide_hole_is_named_by_its_first_write() {
    let mut run = normal();
    run.stored = log(&[("a", 1), ("a", 2), ("a", 3), ("a", 4)]);
    garble(&mut run, "a", 2);
    lose(&mut run, "a", 3);
    assert_eq!(said(&run), "fail: A hole: write 2 of a has the wrong text, but its later write 4 is there.");
}

/// The first client lost its last writes, and the second one kept a higher number. That is two clients, not a hole.
#[test]
fn clients_are_looked_at_apart() {
    let mut run = normal();
    run.stored = log(&[("a", 1), ("b", 1), ("b", 2), ("b", 3)]);
    assert_eq!(said(&run), "pass: 4 writes of the old copy survived, each with all the earlier ones of its client.");
}

/// The good run skips from write 2 to write 5, which the new copy confirmed. With a later power-off, the old copy would
/// have confirmed it, and then it is a hole.
#[test]
fn the_numbers_may_skip_after_the_power_off() {
    let mut run = normal();
    assert!(said(&run).starts_with("pass"));
    run.power_off_ns = Some(at(310));
    assert!(said(&run).starts_with("pass"), "at the same moment is not before");
    run.power_off_ns = Some(at(310) + 1);
    assert_eq!(said(&run), "fail: A hole: write 3 of a is missing, but its later write 5 is there.");
}

/// The fault is no border: a paused worker's machine goes on confirming until its power is off.
#[test]
fn a_hole_after_the_fault_fails() {
    let mut run = normal();
    run.calls.insert(8, told("b", 5, (230, 240), 8));
    run.calls.retain(|call| (call.client.as_str(), call.start_ns) != ("b", at(306)));
    assert_eq!(said(&run), "fail: A hole: write 3 of b is missing, but its later write 5 is there.");
}

#[test]
fn too_little_evidence_is_no_pass() {
    let mut run = normal();
    run.power_off_ns = None;
    assert_eq!(
        said(&run),
        "not_run: The power-off was never confirmed, so nothing shows which copy confirmed a write."
    );
    // The first write of a client has none before it.
    let mut run = normal();
    run.stored = log(&[("a", 1), ("b", 1)]);
    assert_eq!(
        said(&run),
        "not_run: No write of the old copy survived that had an earlier one, so there was no place for a hole."
    );
}
