//! A write that was lost with the old copy, and that an earlier attempt brought to the new copy later. On 29 December,
//! that looked like a hole.
//!
//! After a network cut, a client tries again and again, and nobody answers. When the old worker is back for a moment, the
//! old copy confirms the next attempt, and dies. The first attempts are still on their way, and reach the new copy.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::history::{Answer, Call};
use resurgo_quorum::judge::judge;
use resurgo_quorum::stored::Stored;

use crate::run::{at, call, failed, log, lose, normal, strict, told};

/// b's write 2 is lost, as promise 1 allows. Its write 3 got no answer at first. The old copy confirmed the second attempt
/// with index 6, and that is lost too. But the first attempt reached the new copy, which gave it index 5.
fn late() -> Evidence {
    let mut run = normal();
    let second = run.calls.iter().position(|call| call.end_ns == at(150)).unwrap();
    run.calls.insert(second, call("b", 3, (112, 138), Answer::Unknown));
    run.stored = log(&[("a", 1), ("b", 1), ("d", 1), ("a", 2), ("a", 5), ("b", 3), ("b", 5), ("d", 2)]);
    ended(&mut run, 310).answer = Answer::Confirmed { index: 4 };
    run
}

/// The client's call that ended at this moment.
fn ended(run: &mut Evidence, end: u64) -> &mut Call {
    run.calls.iter_mut().find(|call| call.end_ns == at(end)).unwrap()
}

#[test]
fn it_is_no_hole() {
    let judged = judge(&late());
    // It didn't survive either: that would be 4.
    let said = "pass: 3 writes of the old copy survived, each with all the earlier ones of its client.";
    assert_eq!(judged.promises[1].to_string(), said);
    assert!(judged.passed, "{judged:#?}");
    // As much is lost as if it had never come.
    let mut without = normal();
    lose(&mut without, "b", 2);
    assert_eq!(judged.numbers, judge(&without).numbers);
}

/// A later write that survived was in the snapshot, so this one should have been too.
#[test]
fn it_makes_a_hole_like_any_lost_write() {
    let mut run = late();
    ended(&mut run, 110).seq = 1;
    run.stored.as_mut().unwrap().push(Stored { index: 8, client: "b".into(), seq: 4, intact: true });
    let said =
        "fail: A hole: write 3 of b was lost, and an earlier attempt of it came late, but its later write 4 is there.";
    assert_eq!(judge(&run).promises[1].to_string(), said);
}

/// Without each of these, nothing explains the other index. Then it is a hole as before, and the log is damaged.
#[test]
fn nothing_else_is_excused() {
    let judged = |change: fn(&mut Evidence)| {
        let mut run = late();
        change(&mut run);
        (failed(&run).contains(&"no holes"), judge(&run).strange)
    };
    let hole = || (true, vec!["Stored at another index than the client was told: write 3 of b at index 5.".to_owned()]);
    assert_eq!(judged(|_| {}), (false, vec![]));
    assert_eq!(judged(|run| ended(run, 138).answer = Answer::Failed), hole(), "refused, so it can't come late");
    assert_eq!(judged(|run| run.calls.retain(|call| call.end_ns != at(138))), hole(), "there was no other attempt");
    assert_eq!(judged(|run| ended(run, 138).client = "a".into()), hole(), "it was another client's");
    let after = judged(|run| {
        let first = run.calls.iter().position(|call| call.end_ns == at(138)).unwrap();
        let first = run.calls.remove(first);
        run.calls.push(first);
    });
    assert_eq!(after, hole(), "it was sent later than the one that was confirmed");
    assert_eq!(judged(|run| run.snapshot_ns = Some(at(150) + 1)), hole(), "the snapshot had to hold it");
    assert_eq!(judged(|run| run.snapshot_ns = None), hole(), "nobody knows whether the snapshot had to hold it");
    // The new copy confirmed it, so its index has to be right. It is no hole, because only the old copy's writes count.
    let (hole, strange) = judged(|run| (run.fault_ns, run.power_off_ns) = (at(145), Some(at(150))));
    assert_eq!((hole, strange.len()), (false, 1), "it was not lost");
}

/// A confirmed write has to be in the snapshot then. That it came back by chance doesn't help.
#[test]
fn strict_mode_does_not_allow_it() {
    let mut run = strict();
    let first = run.calls.iter().position(|call| call.client == "b" && call.seq == 3).unwrap();
    run.calls.insert(first + 1, told("b", 3, (150, 160), 9));
    run.calls.retain(|call| call.end_ns != at(311));
    let late = "write 3 of b was lost, and an earlier attempt of it came late";
    assert_eq!(
        judge(&run).promises[4].to_string(),
        format!("fail: Lost 1 of the 6 confirmed writes. The first: {late}.")
    );
}
