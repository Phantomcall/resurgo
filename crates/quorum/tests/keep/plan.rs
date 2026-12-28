//! The seed decides when the fault begins.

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
