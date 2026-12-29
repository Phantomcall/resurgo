//! The seed decides when the fault begins, and when a second event does.

use resurgo_quorum::run::harder::{Event, Moment, Second};
use resurgo_quorum::run::plan::{Fault, Plan, fault_after_ms};

/// If one of these ever changes, `quorum replay` no longer repeats the runs that were saved before.
#[test]
fn a_seed_always_gives_the_same_moment() {
    assert_eq!([0, 1, 7, u64::MAX].map(fault_after_ms), [13_262, 16_004, 10_888, 11_074]);
}

#[test]
fn the_moments_are_spread_over_the_whole_time() {
    let moments: Vec<_> = (0..1_000).map(fault_after_ms).collect();
    assert!(moments.iter().all(|ms| (10_000..=20_000).contains(ms)));
    // Every second of the ten gets its share. Exactly even would be 100 for each.
    for second in 10..20 {
        let share = moments.iter().filter(|ms| *ms / 1_000 == second).count();
        assert!((60..=140).contains(&share), "{share} of 1000 between second {second} and the next");
    }
}

/// The report counts normal and strict runs apart, so a plan has to say the truth about itself.
#[test]
fn a_new_plan_follows_from_its_seed() {
    let plan = |strict| Plan::new("r-1".into(), Fault::Power, strict, 7, "abc".into());
    let (normal, strict) = (plan(false), plan(true));
    assert_eq!((normal.seed, normal.fault_after_ms, normal.strict), (7, 10_888, false));
    assert_eq!((strict.seed, strict.fault_after_ms, strict.strict), (7, 10_888, true));
    // The strict proxy holds a reply for up to a whole recovery. A client that gives up sooner is told nothing.
    assert_eq!((normal.load.timeout_ms, strict.load.timeout_ms), (2_000, 60_000));
    assert_eq!((normal.load.clients, strict.load.clients), (8, 24));
}

#[test]
fn a_plan_is_read_back_as_it_was() {
    let plan = crate::saved::plan(true);
    let text = serde_json::to_string(&plan).unwrap();
    assert!(text.contains(r#""fault":"power""#), "{text}");
    assert_eq!(serde_json::from_str::<Plan>(&text).unwrap(), plan);
}

/// As Quorum saved it on 28 December, before there was a replay.
#[test]
fn a_plan_from_before_the_first_replay_can_still_be_read() {
    let mut plan = crate::saved::plan(false);
    let text = serde_json::to_string(&plan).unwrap();
    assert!(!text.contains("replay_of"), "{text}");
    assert_eq!(serde_json::from_str::<Plan>(&text).unwrap(), plan);
    plan.replay_of = Some("r-0".into());
    let text = serde_json::to_string(&plan).unwrap();
    assert_eq!(serde_json::from_str::<Plan>(&text).unwrap(), plan);
}

/// The same for the second event of a harder case.
#[test]
fn a_seed_always_gives_the_same_second_moment() {
    let moments = |event, fault| {
        [0, 1, 7, u64::MAX].map(|seed| {
            let second = Second::new(event, fault, seed).unwrap();
            (second.once, second.after_ms)
        })
    };
    use Moment::{Rerouting, Restoring, Suspected};
    assert_eq!(
        moments(Event::LifelineDies, Fault::Power),
        [(Restoring, 163), (Rerouting, 205), (Restoring, 2), (Rerouting, 18)]
    );
    assert_eq!(
        moments(Event::NewWorkerDies, Fault::Power),
        [(Restoring, 163), (Restoring, 205), (Restoring, 2), (Restoring, 18)]
    );
    assert_eq!(
        moments(Event::OldWorkerReturns, Fault::Network),
        [(Suspected, 635), (Suspected, 1157), (Suspected, 1113), (Suspected, 1061)]
    );
}

/// A step of Lifeline's lasts 300 milliseconds at least, and it cuts the power 2 seconds after it suspects the worker.
#[test]
fn a_second_event_can_come_in_time() {
    let mut steps = [0, 0];
    for seed in 0..1_000 {
        let second = |event, fault| Second::new(event, fault, seed).unwrap();
        let dies = second(Event::LifelineDies, Fault::Power);
        steps[usize::from(dies.once == Moment::Rerouting)] += 1;
        assert!(dies.after_ms <= 250 && second(Event::NewWorkerDies, Fault::Power).after_ms <= 250);
        assert!(second(Event::OldWorkerReturns, Fault::Pause).after_ms <= 1_500);
    }
    assert!(steps.iter().all(|seeds| *seeds > 400), "Lifeline hardly ever dies in one of the steps: {steps:?}");
}

#[test]
fn an_event_that_makes_no_sense_is_refused() {
    let refused = |event, fault| format!("{}", Second::new(event, fault, 7).unwrap_err());
    assert_eq!(
        refused(Event::OldWorkerReturns, Fault::Power),
        "--then old-worker-returns can't follow --fault power\nNext: quorum run --fault network --then old-worker-returns"
    );
    for (event, fault) in [
        (Event::LifelineDies, Fault::Network),
        (Event::LifelineDies, Fault::Pause),
        (Event::NewWorkerDies, Fault::Network),
        (Event::NewWorkerDies, Fault::Pause),
    ] {
        assert!(refused(event, fault).contains("can't follow"));
    }
}

/// Plans from before there were harder cases don't name one, and the new ones are read back as they were.
#[test]
fn a_plan_names_its_second_event() {
    let mut plan = crate::saved::plan(false);
    assert!(!serde_json::to_string(&plan).unwrap().contains("second"));
    plan.second = Some(Second { event: Event::NewWorkerDies, once: Moment::Restoring, after_ms: 120 });
    let text = serde_json::to_string(&plan).unwrap();
    assert!(text.contains(r#""second":{"event":"new-worker-dies","once":"restoring","after_ms":120}"#), "{text}");
    assert_eq!(serde_json::from_str::<Plan>(&text).unwrap(), plan);
}
