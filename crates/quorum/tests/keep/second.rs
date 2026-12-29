//! What the second event of a harder case changes in the evidence. It may excuse something only if it happened.

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::keep::{Folder, Moments, load};
use resurgo_quorum::run::harder::{Event, Second};
use resurgo_quorum::run::plan::{Fault, Plan};
use resurgo_quorum::watch::suspicion::{ALIVE_AGAIN, DROPPED, RAISED};
use serde_json::{Value, json};

use crate::run::normal;
use crate::saved::{Saved, plan, save};

/// A saved run in which this second event happened. Nobody has cut any power.
fn saved(event: Event, fault: Fault) -> Saved {
    let saved = save(normal());
    let second = Some(Second::new(event, fault, 7).unwrap());
    saved.folder.write_json(Folder::PLAN, &Plan { fault, second, ..plan(false) }).unwrap();
    change(&saved, |moments| {
        moments.second_ns = moments.fault_ns.map(|fault| fault + 1);
        moments.power_off_ns = None;
    });
    saved
}

fn change(saved: &Saved, change: impl FnOnce(&mut Moments)) {
    let text = saved.folder.read(Folder::MOMENTS).unwrap().unwrap();
    let mut moments = serde_json::from_str(&text).unwrap();
    change(&mut moments);
    saved.folder.write_json(Folder::MOMENTS, &moments).unwrap();
}

/// What Lifeline said about the worker, one second after the other. It makes no record if it calls the recovery off at once.
fn log(saved: &Saved, said: &[&str]) {
    std::fs::remove_file(saved.folder.path(Folder::RECOVERY)).unwrap();
    let lines: Vec<_> = (10..)
        .zip(said)
        .map(|(second, what)| format!("2026-12-29T11:03:{second}Z  {what} worker=\"worker-0\"\n"))
        .collect();
    saved.folder.write(Folder::LIFELINE_LOG, &lines.concat()).unwrap();
}

fn read(saved: &Saved) -> Evidence {
    load(&saved.folder).unwrap().evidence
}

/// The old copy goes on in each of these, so only Lifeline can say whether it had anything to do with that.
#[test]
fn a_recovery_is_called_off_only_if_lifeline_says_so() {
    let called_off = |said: &[&str]| {
        let saved = saved(Event::OldWorkerReturns, Fault::Pause);
        log(&saved, said);
        read(&saved).called_off
    };
    assert!(called_off(&[RAISED, DROPPED]));
    assert!(called_off(&[RAISED, ALIVE_AGAIN]));
    assert!(!called_off(&[]), "it never noticed anything");
    assert!(!called_off(&[RAISED]), "it crashed");
    assert!(!called_off(&[RAISED, "", "", "", "", "", "", ALIVE_AGAIN]), "it did nothing for 7 seconds");

    // After the first step, it says so in its record.
    let saved = saved(Event::OldWorkerReturns, Fault::Pause);
    let mut record: Value = serde_json::from_str(&saved.folder.read(Folder::RECOVERY).unwrap().unwrap()).unwrap();
    record["called_off"] = json!(true);
    saved.folder.write_json(Folder::RECOVERY, &record).unwrap();
    assert!(!read(&saved).called_off, "it had begun to restore");
    record["steps"].as_array_mut().unwrap().retain(|step| step["step"] == "suspected" || step["step"] == "fencing");
    record["called_off"] = json!(false);
    saved.folder.write_json(Folder::RECOVERY, &record).unwrap();
    assert!(!read(&saved).called_off, "it failed for another reason");
    record["called_off"] = json!(true);
    saved.folder.write_json(Folder::RECOVERY, &record).unwrap();
    assert!(read(&saved).called_off);
}

/// Quorum doesn't take Lifeline's word for what it can see itself.
#[test]
fn nothing_is_called_off_once_the_power_was_cut() {
    let saved = saved(Event::OldWorkerReturns, Fault::Network);
    log(&saved, &[RAISED, DROPPED]);
    change(&saved, |moments| moments.power_off_ns = moments.fault_ns.map(|fault| fault + 2));
    assert!(!read(&saved).called_off);
}

#[test]
fn an_event_that_did_not_happen_excuses_nothing() {
    let returns = saved(Event::OldWorkerReturns, Fault::Pause);
    log(&returns, &[RAISED, DROPPED]);
    let dies = saved(Event::NewWorkerDies, Fault::Power);
    assert!(read(&returns).called_off && read(&dies).helped);
    assert!(!read(&returns).helped && !read(&dies).called_off, "each has its own excuse");
    for saved in [&returns, &dies] {
        change(saved, |moments| moments.second_ns = None);
    }
    assert!(!read(&returns).called_off && !read(&dies).helped);
}
