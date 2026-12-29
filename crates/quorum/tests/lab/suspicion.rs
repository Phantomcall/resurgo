//! What Lifeline's log says about a worker that looked dead. The lines are from 29 December.

use resurgo_quorum::watch::suspicion::{DROPPED, RAISED, Suspicion, last};

const SNAPSHOT: &str =
    "2026-12-29T08:59:19.1Z  INFO resurgo_lifeline::snapshots: snapshot ready machine=\"r-1\" ms=137\n";
const SUSPECTED: &str = "2026-12-29T08:59:22.354501Z  WARN resurgo_lifeline::detect: suspected: virtax reports the worker \
                         as dead worker=\"worker-0\"\n";
const FALSE_ALARM: &str = "2026-12-29T08:59:23.354790Z  WARN resurgo_lifeline::detect: false alarm: the worker is alive worker=\"worker-0\"\n";

#[test]
fn the_last_word_counts() {
    let said = |lines: &[&str]| last(&lines.concat(), "worker-0");
    assert_eq!(said(&[]), None);
    assert_eq!(said(&[SNAPSHOT]), None);
    assert_eq!(said(&[SNAPSHOT, SUSPECTED, SNAPSHOT]), Some(Suspicion::Raised));
    assert_eq!(said(&[SUSPECTED, FALSE_ALARM, SNAPSHOT]), Some(Suspicion::Dropped));
    // It crashed after the second one.
    assert_eq!(said(&[SUSPECTED, FALSE_ALARM, SUSPECTED]), Some(Suspicion::Raised));
    assert_eq!(last(&[SUSPECTED, FALSE_ALARM].concat(), "worker-1"), None);
}

/// If Lifeline ever says it in other words, Quorum no longer understands it, and this has to be noticed here.
#[test]
fn lifeline_still_says_it_in_these_words() {
    let source = include_str!("../../../lifeline/src/detect.rs");
    for words in [RAISED, DROPPED] {
        assert!(source.contains(&format!("\"{words}\"")), "{words:?}");
    }
}
