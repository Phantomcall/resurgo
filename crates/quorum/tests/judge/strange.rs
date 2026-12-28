//! Damage that no promise is about. It fails the run, although every promise was kept.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::history::Answer;
use resurgo_quorum::judge::judge;
use resurgo_quorum::stored::Stored;

use crate::run::{at, call, failed, garble, normal, strict};

/// What is strange about a run in which every promise was kept.
fn strange(run: &Evidence) -> Vec<String> {
    let judged = judge(run);
    assert_eq!(failed(run), [""; 0]);
    assert_eq!(judged.passed, judged.strange.is_empty());
    judged.strange
}

fn store(run: &mut Evidence, index: u64, client: &str, seq: u64) {
    run.stored.as_mut().unwrap().push(Stored { index, client: client.into(), seq, intact: true });
}

#[test]
fn a_write_that_is_stored_twice() {
    let mut run = normal();
    store(&mut run, 8, "a", 5);
    assert_eq!(
        strange(&run),
        [
            "Stored twice: write 5 of a at index 8.",
            "Stored at another index than the client was told: write 5 of a at index 8."
        ]
    );
}

/// Only the places where it breaks count, and not every write after them.
#[test]
fn an_index_that_is_missing() {
    let mut run = normal();
    run.calls[9].answer = Answer::Confirmed { index: 6 };
    run.calls[10].answer = Answer::Confirmed { index: 7 };
    run.direct[1].answer = Answer::Confirmed { index: 8 };
    run.stored.as_mut().unwrap()[5..].iter_mut().for_each(|write| write.index += 1);
    assert_eq!(strange(&run), ["Not the next index in the log: write 5 of a at index 6."]);
}

/// Like `strict-094103` on 26 December. The clients used numbers that the service had from before, so every write that
/// they were told about was there already, and none could be lost. All five promises look kept.
#[test]
fn a_log_that_was_not_empty() {
    let mut run = strict();
    for seq in 4..=9 {
        store(&mut run, 4 + seq, "a", seq);
    }
    assert_eq!(
        strange(&run),
        ["Stored, but nobody in this run can have written it: write 4 of a at index 8, and 5 more."]
    );
}

/// An attempt that got no answer may have been stored. One that was refused was not.
#[test]
fn a_write_that_was_refused() {
    let mut run = normal();
    store(&mut run, 8, "b", 6);
    run.calls.push(call("b", 6, (320, 330), Answer::Unknown));
    assert_eq!(strange(&run), [""; 0]);
    run.calls[11].answer = Answer::Failed;
    assert_eq!(strange(&run), ["Stored, but nobody in this run can have written it: write 6 of b at index 8."]);
}

/// No promise covers it in normal mode, because the new copy took the write.
#[test]
fn a_wrong_text_in_the_new_copy() {
    let mut run = normal();
    garble(&mut run, "a", 5);
    assert_eq!(strange(&run), ["Stored with the wrong text: write 5 of a at index 5."]);
}

#[test]
fn an_index_that_the_client_was_not_told() {
    let mut run = normal();
    let last = run.calls.iter_mut().find(|call| call.end_ns == at(311)).unwrap();
    last.answer = Answer::Confirmed { index: 9 };
    assert_eq!(strange(&run), ["Stored at another index than the client was told: write 5 of b at index 6."]);
}
