//! What Lifeline's log says about a worker that looked dead. The lines are from 29 December.

use resurgo_quorum::watch::suspicion::{ALIVE_AGAIN, ANSWERS, DROPPED, NOTICED, RAISED, STOPPED, Suspicion, last};

const SNAPSHOT: &str =
    "2026-12-29T11:03:21.4Z  INFO resurgo_lifeline::snapshots: snapshot ready machine=\"r-1\" ms=137\n";
const SUSPECTED: &str = "2026-12-29T11:03:26.065649Z  WARN resurgo_lifeline::detect: suspected: virtax reports the \
                         worker as dead worker=\"worker-0\"\n";
const FALSE_ALARM: &str = "2026-12-29T11:03:27.066790Z  WARN resurgo_lifeline::detect: false alarm: the worker is alive worker=\"worker-0\"\n";
/// 2.002 seconds after the suspicion, at the look at which Lifeline would have cut the power.
const AGAIN: &str =
    "2026-12-29T11:03:28.067373Z  INFO resurgo_lifeline::detect: the worker is alive again worker=\"worker-0\"\n";

fn said(lines: &[&str]) -> Option<Suspicion> {
    last(&lines.concat(), "worker-0")
}

#[test]
fn the_last_word_counts() {
    assert_eq!(said(&[]), None);
    assert_eq!(said(&[SNAPSHOT]), None);
    assert_eq!(said(&[SNAPSHOT, SUSPECTED, SNAPSHOT]), Some(Suspicion::Raised));
    assert_eq!(said(&[SUSPECTED, FALSE_ALARM, SNAPSHOT]), Some(Suspicion::Dropped));
    assert_eq!(said(&[SNAPSHOT, &SUSPECTED.replace(RAISED, NOTICED)]), Some(Suspicion::Raised));
    // It crashed after the second one.
    assert_eq!(said(&[SUSPECTED, FALSE_ALARM, SUSPECTED]), Some(Suspicion::Raised));
    assert_eq!(last(&[SUSPECTED, FALSE_ALARM].concat(), "worker-1"), None);
}

/// A Lifeline that ignores a dead worker says the same when that one is back, only much later.
#[test]
fn a_worker_that_is_alive_again_has_to_be_so_in_time() {
    assert_eq!(said(&[SUSPECTED, AGAIN, SNAPSHOT]), Some(Suspicion::Dropped));
    let at = |time| AGAIN.replace("11:03:28.067373Z", time);
    assert_eq!(said(&[SUSPECTED, &at("11:03:32.065Z")]), Some(Suspicion::Dropped));
    assert_eq!(said(&[SUSPECTED, &at("11:03:32.066Z")]), Some(Suspicion::Outlived));
    // Without the time, or without the suspicion, nobody knows.
    assert_eq!(said(&[SUSPECTED, &at("later")]), Some(Suspicion::Outlived));
    assert_eq!(said(&[AGAIN]), Some(Suspicion::Outlived));
}

/// Lifeline asks the workers itself too. If one misses a few answers, it says so long before it acts.
#[test]
fn a_worker_that_answers_again_was_only_suspected() {
    let stopped = SUSPECTED.replace(RAISED, STOPPED);
    let answers = |time| AGAIN.replace(ALIVE_AGAIN, ANSWERS).replace("11:03:28.067373Z", time);
    assert_eq!(said(&[SNAPSHOT, &stopped]), Some(Suspicion::Raised));
    assert_eq!(said(&[&stopped, &answers("11:03:27.5Z")]), Some(Suspicion::Dropped));
    assert_eq!(said(&[&stopped, &answers("11:03:59Z")]), Some(Suspicion::Outlived));
    // It was silent for too long, so it was dead.
    assert_eq!(said(&[&stopped, &SUSPECTED.replace(RAISED, NOTICED)]), Some(Suspicion::Raised));
}

/// If Lifeline ever says it in other words, Quorum no longer understands it, and this has to be noticed here.
#[test]
fn lifeline_still_says_it_in_these_words() {
    let (detect, watch) =
        (include_str!("../../../lifeline/src/detect.rs"), include_str!("../../../lifeline/src/watch.rs"));
    for (source, words) in [
        (detect, RAISED),
        (detect, NOTICED),
        (detect, DROPPED),
        (detect, ALIVE_AGAIN),
        (watch, STOPPED),
        (watch, ANSWERS),
    ] {
        assert!(source.contains(&format!("\"{words}\"")), "{words:?}");
    }
}
