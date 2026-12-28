//! Files that were cut off, lost or mixed up. Such a run gets no outcome, because every outcome would be a guess.

use std::fs;

use resurgo_quorum::keep::{Folder, conclude, load};

use crate::run::normal;
use crate::saved::{Saved, save};

/// What is said about a good run after this change to its files.
fn refused(change: impl FnOnce(&Saved)) -> String {
    let saved = save(normal());
    change(&saved);
    let said = format!("{:#}", conclude(&saved.folder).unwrap_err());
    assert_eq!(saved.folder.read(Folder::SUMMARY).unwrap(), None, "it got an outcome all the same");
    said
}

fn replace(saved: &Saved, file: &str, from: &str, to: &str) {
    let text = saved.folder.read(file).unwrap().unwrap();
    let changed = text.replacen(from, to, 1);
    assert_ne!(changed, text, "the test changed nothing");
    saved.folder.write(file, &changed).unwrap();
}

fn without_last_line(saved: &Saved, file: &str) {
    let text = saved.folder.read(file).unwrap().unwrap();
    let end = text.trim_end().rfind('\n').unwrap() + 1;
    saved.folder.write(file, &text[..end]).unwrap();
}

#[test]
fn a_missing_file_is_named() {
    for file in [Folder::PLAN, Folder::MOMENTS, Folder::HISTORY, Folder::DIRECT, Folder::PROBE] {
        let said = refused(|saved| fs::remove_file(saved.folder.path(file)).unwrap());
        assert_eq!(said, format!("{file}: it is missing"));
    }
}

/// These two are evidence themselves. Without them the run is judged, and fails.
#[test]
fn a_service_or_a_lifeline_that_said_nothing_is_no_damage() {
    let saved = save(normal());
    fs::remove_file(saved.folder.path(Folder::STORED)).unwrap();
    fs::remove_file(saved.folder.path(Folder::RECOVERY)).unwrap();
    let read = load(&saved.folder).unwrap();
    assert_eq!((read.evidence.stored, read.recovery), (None, None));
    assert!(!conclude(&saved.folder).unwrap().passed);
}

#[test]
fn a_lost_line_is_noticed() {
    let said = refused(|saved| without_last_line(saved, Folder::HISTORY));
    assert!(said.starts_with("history.jsonl: it has 9 confirmed, 0 failed, 1 unknown, but the clients counted 10"));
    let said = refused(|saved| without_last_line(saved, Folder::DIRECT));
    assert!(said.starts_with("direct.jsonl: it has 1 confirmed"), "{said}");
    let said = refused(|saved| without_last_line(saved, Folder::PROBE));
    assert_eq!(said, "probe.jsonl: it has 4 lines, but the probe counted 5");
}

#[test]
fn a_run_that_broke_off_is_not_judged() {
    let said = refused(|saved| {
        let text = saved.folder.read(Folder::MOMENTS).unwrap().unwrap();
        let mut moments: serde_json::Value = serde_json::from_str(&text).unwrap();
        moments["counted"] = serde_json::Value::Null;
        saved.folder.write_json(Folder::MOMENTS, &moments).unwrap();
    });
    assert_eq!(said, "moments.json: the run broke off, so its files may miss their ends");
    let said = refused(|saved| saved.folder.write(Folder::MOMENTS, "{}").unwrap());
    assert_eq!(said, "moments.json: the run ended before its fault, so there is nothing to judge");
}

#[test]
fn a_file_in_another_format_is_refused() {
    let said = refused(|saved| replace(saved, Folder::PLAN, "\"seed\"", "\"sede\""));
    assert!(said.starts_with("plan.json: not in the agreed format: unknown field `sede`"), "{said}");
    let said = refused(|saved| replace(saved, Folder::MOMENTS, "\"clock\"", "\"clocks\""));
    assert!(said.starts_with("moments.json: not in the agreed format: unknown field `clocks`"), "{said}");
    let said = refused(|saved| replace(saved, Folder::PROBE, "\"end_ns\"", "\"ends\""));
    assert!(said.starts_with("probe.jsonl, line 1: not in the agreed format"), "{said}");
    let said = refused(|saved| replace(saved, Folder::STORED, "[", ""));
    assert!(said.starts_with("stored.json, column "), "{said}");
    let said = refused(|saved| saved.folder.write(Folder::RECOVERY, "{").unwrap());
    assert!(said.starts_with("recovery.json: not in the agreed format"), "{said}");
}

/// Such as a folder that was copied and renamed.
#[test]
fn files_of_another_run_are_refused() {
    let said = refused(|saved| replace(saved, Folder::PLAN, "r-20261228-005332", "r-1"));
    assert_eq!(said, "plan.json: it belongs to run r-1, not r-20261228-005332");
    let said = refused(|saved| replace(saved, Folder::DIRECT, "r-20261228-005332", "r-1"));
    assert_eq!(said, "direct.jsonl, line 1: it belongs to run r-1, not r-20261228-005332");
}
