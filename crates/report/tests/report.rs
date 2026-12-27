//! Runs the whole report on made-up results folders.

use std::{fs, path::Path};

use resurgo_report::{CODE_FREEZE, EVIDENCE, Options, Problem, README, run};
use serde_json::{Value, json};
use tempfile::TempDir;

const START: &str = "<!-- results: written by `cargo run -p resurgo-report`, don't edit by hand -->";
const END: &str = "<!-- end of results -->";

fn repo() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("results")).unwrap();
    fs::write(dir.path().join(README), format!("# Resurgo\n\nBefore.\n\n{START}\nold\n{END}\n\nAfter.\n")).unwrap();
    dir
}

fn summary(id: &str) -> Value {
    json!({
        "run": id, "fault": "power", "strict": false, "seed": 7,
        "commit": "3101450aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "fault_at": "2026-12-31T10:00:00Z", "first_good_answer_ms": 11_170, "first_confirmed_write_ms": 11_300,
        "data_lost_ms": 2_000, "writes_confirmed": 4_000,
        "promises": { "1": "pass", "2": "pass", "3": "pass", "4": "pass", "5": "not_run" },
        "recovery": "rec_1", "result": "pass"
    })
}

fn save(repo: &TempDir, id: &str, change: impl FnOnce(&mut Value)) {
    let mut value = summary(id);
    change(&mut value);
    write(repo, id, "summary.json", &value);
}

fn write(repo: &TempDir, id: &str, file: &str, value: &Value) {
    let folder = repo.path().join("results").join(id);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(file), value.to_string()).unwrap();
}

fn report(repo: &TempDir, check: bool) -> Result<String, Vec<Problem>> {
    run(&Options { root: repo.path().into(), counted_from: CODE_FREEZE.parse().unwrap(), check })
}

fn read(repo: &TempDir, file: impl AsRef<Path>) -> String {
    fs::read_to_string(repo.path().join(file)).unwrap()
}

/// The one problem a broken run causes. Also proves that nothing was written.
fn refused(change: impl FnOnce(&mut Value)) -> String {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    save(&repo, "r-0002", change);
    let before = read(&repo, README);
    let problems = report(&repo, false).unwrap_err();
    assert_eq!(read(&repo, README), before);
    assert!(!repo.path().join(EVIDENCE).exists());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].place, "results/r-0002/summary.json");
    problems[0].what.clone()
}

#[test]
fn numbers_come_from_the_runs() {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    save(&repo, "r-0002", |s| s["first_good_answer_ms"] = json!(15_900));
    save(&repo, "r-0003", |s| s["first_good_answer_ms"] = json!(10_000));
    save(&repo, "r-0004", |s| {
        s["strict"] = json!(true);
        s["data_lost_ms"] = json!(0);
        s["first_confirmed_write_ms"] = json!(15_100);
        s["promises"]["5"] = json!("pass");
    });
    let shown = report(&repo, false).unwrap();
    let readme = read(&repo, README);
    assert!(
        readme.starts_with("# Resurgo\n\nBefore.\n") && readme.ends_with("\n\nAfter.\n") && !readme.contains("old")
    );
    assert!(readme.contains("**4 of 4 runs passed.**"), "{readme}");
    assert!(
        readme.contains("| Power cut | 3 | 3 | 11.2 s | [15.9 s](results/r-0002) | 2.0 s | [2.0 s](results/r-0001) |"),
        "{readme}"
    );
    assert!(readme.contains("| Power cut, strict mode | 1 | 1 | 11.2 s |"), "{readme}");
    assert!(readme.contains("was confirmed after 15.1 s (median) and [15.1 s](results/r-0004) (worst).\n"), "{readme}");
    assert!(readme.contains("| Network cut | 0 |"), "{readme}");
    assert!(readme.contains("| 5. Strict mode | 1 | 0 | 0 |"), "{readme}");
    assert!(readme.contains("Code tested: `3101450`."), "{readme}");
    assert!(shown.contains("7 more to run") && shown.lines().all(|l| l.chars().count() <= 80), "{shown}");
}

#[test]
fn failures_are_shown_not_hidden() {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    save(&repo, "r-0002", |s| {
        s["first_good_answer_ms"] = Value::Null;
        s["first_confirmed_write_ms"] = Value::Null;
        s["data_lost_ms"] = Value::Null;
        s["recovery"] = Value::Null;
        s["promises"]["1"] = json!("fail");
        s["promises"]["4"] = json!("fail");
        s["result"] = json!("fail");
    });
    report(&repo, false).unwrap();
    let readme = read(&repo, README);
    assert!(readme.contains("**1 of 2 runs passed.**"), "{readme}");
    assert!(
        readme.contains("| never | [never](results/r-0002) | not known | [not known](results/r-0002) |"),
        "{readme}"
    );
    assert!(readme.contains("- [`r-0002`](results/r-0002) (power cut): promises 1 and 4 were broken"), "{readme}");
    assert!(!readme.contains("In strict mode"), "no strict run, so nothing to say about one: {readme}");

    save(&repo, "r-0003", |s| {
        s["strict"] = json!(true);
        s["first_confirmed_write_ms"] = Value::Null;
        s["promises"]["5"] = json!("fail");
        s["result"] = json!("fail");
    });
    report(&repo, false).unwrap();
    let readme = read(&repo, README);
    assert!(
        readme.contains("snapshot of the new copy covers it. None was in [`r-0003`](results/r-0003).\n"),
        "{readme}"
    );
}

#[test]
fn only_runs_after_the_freeze_count() {
    let repo = repo();
    fs::create_dir(repo.path().join("results/manual-2026-12-26")).unwrap();
    fs::write(repo.path().join("results/README.md"), "notes").unwrap();
    save(&repo, "r-0001", |s| s["fault_at"] = json!("2026-12-30T18:59:59Z"));
    report(&repo, false).unwrap();
    assert!(read(&repo, README).contains("No counted runs yet."));
    assert!(read(&repo, README).contains("1 run made before it is in `results/`."));

    save(&repo, "r-0002", |s| s["fault_at"] = json!("2026-12-30T19:00:00Z"));
    report(&repo, false).unwrap();
    assert!(read(&repo, README).contains("**1 of 1 run passed.**"), "{}", read(&repo, README));
    let evidence: Value = serde_json::from_str(&read(&repo, EVIDENCE)).unwrap();
    assert_eq!(evidence["runs"][0]["counted"], false);
    assert_eq!(evidence["runs"][1]["counted"], true);
}

#[test]
fn a_fault_and_mode_nobody_planned_still_gets_a_row() {
    let repo = repo();
    save(&repo, "r-0001", |s| {
        s["fault"] = json!("network");
        s["strict"] = json!(true);
        s["promises"]["5"] = json!("pass");
    });
    report(&repo, false).unwrap();
    assert!(read(&repo, README).contains("| Network cut, strict mode | 1 | 1 |"));
}

#[test]
fn the_timeline_counts_from_the_fault() {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    let mut recovery = json!({
        "id": "rec_1", "machine": "shop", "from": "worker-0", "to": "worker-1", "point": "pnt_1", "result": "done",
        "steps": [{ "step": "suspected", "at": "2026-12-31T10:00:08.790Z" }, { "step": "fencing", "at": "2026-12-31T10:00:10.854Z" }]
    });
    write(&repo, "r-0001", "recovery.json", &recovery);
    report(&repo, false).unwrap();
    let evidence: Value = serde_json::from_str(&read(&repo, EVIDENCE)).unwrap();
    assert_eq!(evidence["runs"][0]["timeline"]["steps"][1], json!({ "step": "fencing", "after_ms": 10_854 }));

    // Lifeline doesn't always know which worker the machine was on. That must not stop the report.
    recovery["from"] = Value::Null;
    write(&repo, "r-0001", "recovery.json", &recovery);
    report(&repo, false).unwrap();
    let evidence: Value = serde_json::from_str(&read(&repo, EVIDENCE)).unwrap();
    assert_eq!(evidence["runs"][0]["timeline"]["from"], Value::Null);

    recovery["steps"][0]["at"] = json!("2026-12-31T09:59:59Z");
    write(&repo, "r-0001", "recovery.json", &recovery);
    assert!(report(&repo, false).unwrap_err()[0].what.contains("Check the clocks"));

    recovery["id"] = json!("rec_2");
    write(&repo, "r-0001", "recovery.json", &recovery);
    assert!(report(&repo, false).unwrap_err()[0].what.contains("summary.json names `rec_1`"));
}

#[test]
fn broken_runs_are_refused() {
    assert!(refused(|s| s["run"] = json!("r-0009")).contains("its folder is `r-0002`"));
    assert!(refused(|s| s["fault"] = json!("fire")).contains("unknown variant `fire`"));
    assert!(refused(|s| s["result"] = json!("not_run")).contains("must be pass or fail"));
    assert!(refused(|s| s["commit"] = json!(" ")).contains("`commit` is empty"));
    assert!(refused(|s| s["promises"]["3"] = json!("fail")).contains("promise 3 failed"));
    assert!(refused(|s| s["promises"]["3"] = json!("not_run")).contains("promise 3 was not checked"));
    assert!(refused(|s| s["strict"] = json!(true)).contains("promise 5 was not checked"));
    assert!(refused(|s| s["promises"]["5"] = json!("pass")).contains("not in strict mode"));
    assert!(refused(|s| s["first_good_answer_ms"] = Value::Null).contains("never answered"));
    assert!(refused(|s| s["first_confirmed_write_ms"] = Value::Null).contains("never confirmed a write"));
    assert!(refused(|s| s["promises"] = json!({ "1": "pass" })).contains("exactly 1 to 5"));
}

#[test]
fn every_agreed_field_must_be_there() {
    for field in summary("r-0002").as_object().unwrap().keys() {
        let what = refused(|s| drop(s.as_object_mut().unwrap().remove(field)));
        assert!(what.contains(&format!("missing field `{field}`")), "{field}: {what}");
    }
}

#[test]
fn all_problems_are_listed_at_once() {
    let repo = repo();
    fs::create_dir(repo.path().join("results/r-0001")).unwrap();
    save(&repo, "r-0002", |s| s["fault_at"] = json!("yesterday"));
    let problems = report(&repo, false).unwrap_err();
    assert_eq!(problems.len(), 2);
    assert!(problems[0].what.contains("never finished"));
}

#[test]
fn check_notices_a_number_typed_by_hand() {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    assert_eq!(report(&repo, true).unwrap_err().len(), 2);
    report(&repo, false).unwrap();
    report(&repo, true).unwrap();
    let edited = read(&repo, README).replace("11.2 s", "9.2 s");
    fs::write(repo.path().join(README), &edited).unwrap();
    let problems = report(&repo, true).unwrap_err();
    assert_eq!(problems.len(), 1);
    assert_eq!(read(&repo, README), edited);
}

#[test]
fn the_readme_needs_its_markers() {
    for text in [String::new(), START.into(), format!("{END}\n{START}"), format!("{START}{END}{START}{END}")] {
        let repo = repo();
        fs::write(repo.path().join(README), text).unwrap();
        assert_eq!(report(&repo, false).unwrap_err()[0].place, README);
    }
}
