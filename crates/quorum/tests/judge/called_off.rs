//! A recovery that Lifeline called off, because the old worker was back in time. Nothing was restored, so there is only
//! the old copy, and it has to have everything.

use resurgo_quorum::evidence::{Evidence, Returned};
use resurgo_quorum::history::Answer;
use resurgo_quorum::judge::{Numbers, judge};

use crate::run::{at, call, failed, garble, log, lose, probed, told};

/// The worker was cut off at 200, and is back at 340. Nobody answered between them.
fn called_off() -> Evidence {
    Evidence {
        strict: false,
        fault_ns: at(200),
        power_off_ns: None,
        // It is on again, and stays on.
        still_on_ns: Some(at(490)),
        restoring_ns: None,
        snapshot_ns: None,
        returned: Some(Returned { back_ns: at(500), machines: 1, copies: Some(1) }),
        called_off: true,
        helped: false,
        calls: vec![
            told("a", 1, (10, 20), 0),
            told("b", 1, (12, 22), 1),
            told("a", 2, (160, 170), 3),
            call("a", 3, (190, 210), Answer::Unknown),
            call("b", 2, (201, 221), Answer::Unknown),
            told("a", 3, (330, 345), 4),
            told("b", 2, (341, 346), 5),
        ],
        direct: vec![told("d", 1, (25, 26), 2), told("d", 2, (510, 511), 6)],
        probes: vec![
            probed((195, 196), Some("10:00")),
            probed((250, 260), None),
            probed((341, 343), Some("10:00")),
            probed((400, 401), Some("10:00")),
        ],
        stored: log(&[("a", 1), ("b", 1), ("d", 1), ("a", 2), ("a", 3), ("b", 2), ("d", 2)]),
    }
}

fn said(run: &Evidence, promise: usize) -> String {
    judge(run).promises[promise - 1].to_string()
}

#[test]
fn a_good_one_passes() {
    let judged = judge(&called_off());
    assert_eq!(
        judged.promises.each_ref().map(ToString::to_string),
        [
            "pass: Nothing was restored. All 5 confirmed writes are there, and the memory was kept.",
            "pass: 5 writes of the old copy survived, each with all the earlier ones of its client.",
            "pass: Nothing was restored, and the old copy is the only one. It has all 2 writes confirmed after the fault.",
            "pass: The first good answer came 14.3 s after the fault.",
            "not_run: Strict mode was off.",
        ]
    );
    let numbers = Numbers {
        first_good_answer_ms: Some(14_300),
        first_confirmed_write_ms: Some(14_500),
        data_lost_ms: Some(0),
        writes_confirmed: 5,
    };
    assert_eq!(judged.numbers, numbers);
    assert!(judged.passed && judged.strange.is_empty(), "{judged:#?}");
}

/// There is no snapshot that would allow it.
#[test]
fn a_lost_write_fails() {
    let mut run = called_off();
    lose(&mut run, "a", 3);
    let lost = "fail: Nothing was restored. Lost 1 of the 5 confirmed writes. The first: write 3 of a is missing.";
    assert_eq!(said(&run, 1), lost);
    // It was confirmed after the fault, so somebody else must have taken it.
    let taken = "fail: Another copy took a write after the fault: write 3 of a is missing, although it was confirmed.";
    assert_eq!(said(&run, 3), taken);
    // The same for the write that went straight to the machine's address.
    let mut run = called_off();
    lose(&mut run, "d", 2);
    assert_eq!(said(&run, 3), taken.replace("write 3 of a", "write 2 of d"));
    let mut run = called_off();
    garble(&mut run, "a", 1);
    assert_eq!(
        said(&run, 1),
        "fail: Nothing was restored. Lost 1 of the 5 confirmed writes. The first: write 1 of a has the wrong text."
    );
    assert_eq!(failed(&run), ["bounded loss", "no holes"]);
}

#[test]
fn a_service_that_started_again_fails() {
    let mut run = called_off();
    run.probes[3].started_at = Some("10:05".into());
    assert_eq!(failed(&run), ["bounded loss"]);
    assert!(said(&run, 1).contains("started_at was 10:00, and then 10:05"));
}

/// Neither two copies nor none are the old one alone.
#[test]
fn exactly_one_copy_may_run() {
    let with = |copies| {
        let mut run = called_off();
        run.returned = Some(Returned { back_ns: at(500), machines: 1, copies });
        run
    };
    assert_eq!(said(&with(Some(2)), 3), "fail: 2 copies of the machine run.");
    assert_eq!(failed(&with(Some(2))), ["one copy"]);
    assert_eq!(said(&with(Some(0)), 3), "fail: Nothing was restored, but no copy of the machine runs any more.");
    assert_eq!(said(&with(None), 3), "not_run: Nobody counted the copies on both workers.");
}

#[test]
fn a_late_return_fails() {
    let mut run = called_off();
    run.probes[2].start_ns = at(499);
    run.probes[2].end_ns = at(501);
    run.probes.truncate(3);
    assert_eq!(said(&run, 4), "fail: The first good answer came 30.1 s after the fault. The limit is 30.0 s.");
}

#[test]
fn strict_mode_loses_nothing_either() {
    let mut run = called_off();
    run.strict = true;
    assert_eq!(said(&run, 5), "pass: Nothing was restored, and all 5 confirmed writes are there.");
    assert!(judge(&run).passed);
    lose(&mut run, "a", 2);
    assert_eq!(said(&run, 5), "fail: Lost 1 of the 5 confirmed writes. The first: write 2 of a is missing.");
}

#[test]
fn too_little_evidence_is_no_pass() {
    let mut run = called_off();
    run.stored = None;
    for promise in [1, 2, 3] {
        assert!(said(&run, promise).starts_with("not_run: The service's log could not be read"));
    }
    let mut run = called_off();
    run.returned = None;
    assert!(said(&run, 3).starts_with("not_run"));
    let mut run = called_off();
    run.probes.truncate(2);
    assert!(said(&run, 1).starts_with("not_run: The probe has no good answer"));
    let mut run = called_off();
    run.calls.retain(|call| call.end_ns < at(200));
    assert!(said(&run, 3).starts_with("not_run: No write was confirmed after the fault"));
}

/// There is one copy, but not the old one. In strict mode nothing is lost by that, so no other promise shows it.
#[test]
fn the_one_copy_has_to_be_the_old_one() {
    let mut run = called_off();
    run.returned = Some(Returned { back_ns: at(500), machines: 0, copies: Some(1) });
    let other = "fail: Nothing was restored, but the only copy that runs isn't on the old worker.";
    assert_eq!(said(&run, 3), other);
    assert_eq!(failed(&run), ["one copy"]);
}
