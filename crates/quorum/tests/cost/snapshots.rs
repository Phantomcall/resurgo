//! What Lifeline's log says about its snapshots. The lines are from 29 December.

use resurgo_quorum::run::cost::snapshots::{READY, Snapshot, read};

const LOG: &str = "\
2026-12-29T08:20:22.510136Z  INFO resurgo_lifeline::snapshots: protecting machine=\"r-1\" id=\"mch_3d\" every=5s strict=false
2026-12-29T08:20:22.842968Z  INFO resurgo_lifeline::snapshots: snapshot ready machine=\"r-1\" point=\"pnt_d6\" ms=313
2026-12-29T08:20:27.740460Z  INFO resurgo_lifeline::snapshots: snapshot ready machine=\"r-1\" point=\"pnt_34\" ms=209
";

#[test]
fn each_snapshot_is_found() {
    let first = Snapshot { ready_ns: 1_798_532_422_842_968_000, took_ms: 313 };
    let second = Snapshot { ready_ns: 1_798_532_427_740_460_000, took_ms: 209 };
    assert_eq!(read(LOG).unwrap(), [first, second]);
    assert_eq!(read("").unwrap(), []);
}

/// One that is skipped would make the snapshots look rarer than they are.
#[test]
fn a_damaged_line_is_refused() {
    for (old, new) in [("ms=209", "ms=many"), (" ms=209", ""), ("2026-12-29T08:20:27.740460Z", "later")] {
        let said = read(&LOG.replace(old, new)).unwrap_err().to_string();
        assert!(said.starts_with("cannot read this line of Lifeline's log: "), "{said}");
    }
}

/// If Lifeline ever says it in other words, Quorum would find no snapshots, and this has to be noticed here.
#[test]
fn lifeline_still_says_it_in_these_words() {
    let source = include_str!("../../../lifeline/src/snapshots.rs");
    assert!(source.contains(&format!("point, ms, \"{READY}\"")), "{READY:?}");
}
