//! The times that the report publishes.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::judge::{Numbers, judge};

use crate::run::{at, log, normal, strict};

fn measured(run: &Evidence) -> Numbers {
    judge(run).numbers
}

/// The last write that survived was confirmed at 110. b's write 4 was confirmed at 220, after the fault, and is lost.
#[test]
fn a_good_run_is_measured() {
    let numbers = Numbers {
        first_good_answer_ms: Some(10_600),
        first_confirmed_write_ms: Some(11_000),
        data_lost_ms: Some(11_000),
        writes_confirmed: 10,
    };
    assert_eq!(measured(&normal()), numbers);
}

/// Without a write after the fault, it is the time to the fault.
#[test]
fn a_power_cut_loses_what_came_before_it() {
    let mut run = normal();
    run.calls.retain(|call| call.end_ns != at(220));
    assert_eq!(measured(&run).data_lost_ms, Some(9_000));
}

#[test]
fn nothing_lost_is_zero() {
    assert_eq!(measured(&strict()).data_lost_ms, Some(0));
}

#[test]
fn a_part_of_a_millisecond_is_rounded_up() {
    let mut run = normal();
    run.probes[3].end_ns += 1;
    assert_eq!(measured(&run).first_good_answer_ms, Some(10_601));
}

/// Confirmed after the power-off, but sent before it. That may have been the old copy.
#[test]
fn only_a_write_sent_after_the_power_off_is_the_new_copys() {
    let mut run = normal();
    run.power_off_ns = Some(at(305));
    assert_eq!(measured(&run).first_confirmed_write_ms, Some(11_100));
}

#[test]
fn what_cannot_be_measured_is_left_out() {
    let mut run = normal();
    run.power_off_ns = None;
    let nothing = Numbers {
        first_good_answer_ms: None,
        first_confirmed_write_ms: None,
        data_lost_ms: None,
        writes_confirmed: 10,
    };
    assert_eq!(measured(&run), nothing);

    let mut run = normal();
    run.stored = None;
    assert_eq!(measured(&run).data_lost_ms, None);
    // Everything is lost, so there is no last write that survived.
    run.stored = log(&[]);
    assert_eq!(measured(&run).data_lost_ms, None);
}
