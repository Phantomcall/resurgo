//! What a saved run says is what the judge said, and the report accepts it.

use resurgo_quorum::evidence::{Evidence, Returned};
use resurgo_quorum::judge::judge;
use resurgo_quorum::keep::{Clock, Folder, Snapshot, conclude, load};
use resurgo_report::Outcome;

use crate::run::{at, garble, lose, normal, strict};
use crate::saved::{RUN, report, save};

#[test]
fn a_run_is_read_back_as_it_was() {
    for run in [normal(), strict()] {
        let saved = save(run);
        let read = load(&saved.folder).unwrap();
        assert_eq!(read.evidence, saved.evidence);
        assert_eq!(read.plan, crate::saved::plan(saved.evidence.strict));
        assert_eq!(read.recovery.as_deref(), Some("rec_1798419222093"));
        assert_eq!(conclude(&saved.folder).unwrap(), judge(&saved.evidence));
    }
}

/// Section 8 of the PRD has this format.
#[test]
fn the_summary_is_as_agreed() {
    let saved = save(normal());
    conclude(&saved.folder).unwrap();
    let expected = r#"{
  "run": "r-20261228-005332",
  "fault": "power",
  "strict": false,
  "seed": 7,
  "commit": "b1bea7b",
  "fault_at": "2026-12-28T00:53:32.3Z",
  "first_good_answer_ms": 10600,
  "first_confirmed_write_ms": 11000,
  "data_lost_ms": 11000,
  "writes_confirmed": 10,
  "promises": {
    "1": "pass",
    "2": "pass",
    "3": "pass",
    "4": "pass",
    "5": "not_run"
  },
  "reasons": {
    "1": "All 3 writes confirmed before the snapshot are there, and the memory was kept.",
    "2": "4 writes of the old copy survived, each with all the earlier ones of its client.",
    "3": "The new copy has all 2 writes confirmed after the power-off. The old worker came back without a machine, and no other copy took 1 write sent to the old address.",
    "4": "The first good answer came 10.6 s after the fault.",
    "5": "Strict mode was off."
  },
  "strange": [],
  "recovery": "rec_1798419222093",
  "result": "pass"
}
"#;
    assert_eq!(saved.folder.read(Folder::SUMMARY).unwrap().unwrap(), expected);
}

#[test]
fn the_report_accepts_a_good_run() {
    for run in [normal(), strict()] {
        let saved = save(run);
        conclude(&saved.folder).unwrap();
        let shown = report(saved.root.path()).unwrap();
        assert!(shown.passed());
        assert_eq!(shown.run, RUN);
        // The steps are from the real recovery, so this also shows that Lifeline's own file will do.
        let steps = shown.timeline.unwrap().steps;
        assert_eq!((steps[0].step.as_str(), steps[0].after_ms), ("suspected", 7_793));
        assert_eq!((steps[6].step.as_str(), steps[6].after_ms), ("done", 11_066));
    }
}

/// The report refuses a run that contradicts itself. A broken run must not do that, or nobody would see it.
#[test]
fn the_report_accepts_every_broken_run() {
    type Break = fn(&mut Evidence);
    let broken: [(&str, Break); 11] = [
        ("a lost write", |run| lose(run, "a", 2)),
        ("a wrong text in the new copy", |run| garble(run, "a", 5)),
        ("a second copy", |run| run.returned = Some(Returned { back_ns: at(500), machines: 1, copies: Some(1) })),
        ("a late return", |run| run.probes[3..].iter_mut().for_each(|probe| probe.end_ns = at(700))),
        ("no return", |run| run.probes[3..].iter_mut().for_each(|probe| probe.started_at = None)),
        ("a lost memory", |run| run.probes[4].started_at = Some("10:05".into())),
        ("no write after the recovery", |run| run.calls.retain(|call| call.end_ns < at(305))),
        ("no log", |run| run.stored = None),
        ("no old worker", |run| run.returned = None),
        ("impossible times", |run| run.power_off_ns = Some(at(200) - 1)),
        ("no recovery", |run| (run.power_off_ns, run.snapshot_ns, run.returned) = (None, None, None)),
    ];
    for (what, damage) in broken {
        let mut run = normal();
        damage(&mut run);
        let saved = save(run);
        assert!(!conclude(&saved.folder).unwrap().passed, "{what}");
        let shown = report(saved.root.path()).unwrap_or_else(|problems| panic!("{what}: {problems:#?}"));
        assert_eq!(shown.result, Outcome::Fail, "{what}");
    }
}

#[test]
fn a_failed_run_says_why() {
    let mut run = normal();
    lose(&mut run, "a", 2);
    garble(&mut run, "a", 5);
    let saved = save(run);
    conclude(&saved.folder).unwrap();
    let text = saved.folder.read(Folder::SUMMARY).unwrap().unwrap();
    let summary: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        summary["reasons"]["1"],
        "Lost 1 of the 3 writes confirmed before the snapshot. The first: write 2 of a is missing."
    );
    // The lost write also left a gap in the log.
    let strange = [
        "Not the next index in the log: write 2 of b at index 4.",
        "Stored with the wrong text: write 5 of a at index 5.",
    ];
    assert_eq!(summary["strange"], serde_json::json!(strange));
}

/// Judging a run a second time gives the same file.
#[test]
fn a_run_can_be_judged_again() {
    let saved = save(normal());
    let outcome = || {
        conclude(&saved.folder).unwrap();
        saved.folder.read(Folder::SUMMARY).unwrap().unwrap()
    };
    assert_eq!(outcome(), outcome());
}

/// The snapshot's time is ctl-0's, and it may be wrong by a little. The earliest moment is taken, because a write that
/// may have come after the snapshot is allowed to be missing.
#[test]
fn the_snapshots_time_is_corrected() {
    let snapshot = |made_ns| Snapshot { point: "pnt_1".into(), made_ns };
    assert_eq!(snapshot(1_000).began_ns(Clock { ahead_ns: 200, within_ns: 30 }), 770);
    assert_eq!(snapshot(1_000).began_ns(Clock { ahead_ns: -200, within_ns: 30 }), 1_170);
    assert_eq!(snapshot(100).began_ns(Clock { ahead_ns: 200, within_ns: 30 }), 0);
}
