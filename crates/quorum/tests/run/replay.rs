//! `quorum replay`: a new run that repeats a saved one.

use resurgo_quorum::keep::{Folder, load};
use resurgo_quorum::run::harder::{Event, Moment, Second};
use resurgo_quorum::run::plan::{Load, Plan, fault_after_ms};
use resurgo_quorum::run::replay;
use tokio::runtime::Runtime;

use crate::cluster::{Cluster, Flaw, RUN};

const OLD: &str = "r-20261227-090000";

/// A plan whose moment doesn't follow from its seed, as if we had changed since then how a seed is used.
fn old() -> Plan {
    let plan = Plan { run: OLD.into(), commit: "332681c0a1b2".into(), fault_after_ms: 1_200, ..Cluster::plan() };
    assert_ne!(plan.fault_after_ms, fault_after_ms(plan.seed));
    plan
}

#[test]
fn the_fault_comes_at_the_same_moment() {
    let cluster = Cluster::new(Flaw::None);
    let before = Folder::create(&cluster.quorum.root, OLD).unwrap();
    before.write_json(Folder::PLAN, &old()).unwrap();
    let text = before.read(Folder::PLAN).unwrap();

    let plan = replay::plan(&Plan::of(&before).unwrap(), RUN.into(), "6a98036d6b92".into());
    let ended = Runtime::new().unwrap().block_on(cluster.quorum.run(&plan, std::future::pending())).unwrap();
    let judged = ended.verdict.unwrap();
    assert!(judged.passed, "{judged:#?}");
    let saved = load(&cluster.saved()).unwrap();
    let first_call = saved.evidence.calls.iter().map(|call| call.start_ns).min().unwrap();
    let after = (saved.evidence.fault_ns - first_call) / 1_000_000;
    assert!((1_150..1_500).contains(&after), "the fault came {after} ms after the first write, not 1200");
    // Nobody has to guess later where this run came from, and the old one is as it was.
    assert_eq!(saved.plan.replay_of.as_deref(), Some(OLD));
    assert_eq!(before.read(Folder::PLAN).unwrap(), text);
    cluster.assert_clean();
}

#[test]
fn only_the_name_and_the_version_are_new() {
    let mut old = old();
    old.strict = true;
    old.worker = "worker-1".into();
    old.load = Load { clients: 3, timeout_ms: 700, pause_ms: 80, value_bytes: 48 };
    // Not what the seed gives either.
    old.second = Some(Second { event: Event::LifelineDies, once: Moment::Rerouting, after_ms: 999 });
    let new = replay::plan(&old, "r-2".into(), "6a98036d6b92".into());
    let expected =
        Plan { run: "r-2".into(), commit: "6a98036d6b92".into(), replay_of: Some(OLD.into()), ..old.clone() };
    assert_eq!(new, expected);
    // A replay can be repeated too. It names the run that it was made from.
    assert_eq!(replay::plan(&new, "r-3".into(), new.commit.clone()).replay_of.as_deref(), Some("r-2"));
}

#[test]
fn another_version_is_pointed_out() {
    let old = old();
    let same = format!("this repeats {OLD}: the same fault on worker-0, 1.200 s after the load begins");
    assert_eq!(replay::about(&old, &replay::plan(&old, "r-2".into(), old.commit.clone())), same);
    let harder = Second { event: Event::LifelineDies, once: Moment::Rerouting, after_ms: 100 };
    let harder = Plan { second: Some(harder), ..old.clone() };
    let again = replay::plan(&harder, "r-2".into(), old.commit.clone());
    assert_eq!(replay::about(&harder, &again), format!("{same}, and then the same second event"));
    let new = replay::plan(&old, "r-2".into(), "6a98036d6b92".into());
    let other = format!("{same}. But Resurgo is another version now: 6a98036d6b92, and it was 332681c0a1b2");
    assert_eq!(replay::about(&old, &new), other);
}

/// `quorum clean` removes things by the name in the plan, so a wrong one could remove another run's.
#[test]
fn a_plan_in_the_wrong_folder_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let folder = Folder::create(root.path(), "r-1").unwrap();
    let refused = || Plan::of(&folder).unwrap_err().to_string();
    let next = "Next: choose another run. This shows them: ls results/";
    assert_eq!(refused(), format!("run r-1 has no plan\n{next}"));
    folder.write_json(Folder::PLAN, &old()).unwrap();
    assert_eq!(refused(), format!("the plan in run r-1's folder belongs to run {OLD}\n{next}"));
    folder.write(Folder::PLAN, "{}").unwrap();
    let said = refused();
    assert!(said.starts_with("cannot read run r-1's plan: missing field") && said.ends_with(next), "{said}");
}
