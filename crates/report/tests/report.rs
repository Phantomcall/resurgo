//! Runs the whole report on made-up results folders.

use std::{fs, path::Path};

use resurgo_report::{CODE_FREEZE, EVIDENCE, Options, Problem, README, one, run};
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
        "fault_at": "2027-01-01T10:00:00Z", "first_good_answer_ms": 11_170, "first_confirmed_write_ms": 11_300,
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
        readme.starts_with("# Resurgo\n\nBefore.\n") && readme.ends_with("\n\nAfter.\n") && !readme.contains("\nold\n")
    );
    assert!(readme.contains("**4 of 4 runs passed.**"), "{readme}");
    assert!(
        readme.contains("| Power cut | 3 | 3 | 11.2 s | [15.9 s](results/r-0002) | 2.0 s | [2.0 s](results/r-0001) |"),
        "{readme}"
    );
    let strict = "| Power cut, strict mode | 1 | 1 | 11.2 s | [11.2 s](results/r-0004) | none | none |";
    assert!(readme.contains(strict), "{readme}");
    assert!(readme.contains("was confirmed after 15.1 s (median) and [15.1 s](results/r-0004) (worst).\n"), "{readme}");
    assert!(readme.contains("| Network cut | 0 |"), "{readme}");
    assert!(readme.contains("| 5. Strict mode | 1 | 0 | 0 |"), "{readme}");
    assert!(readme.contains("Code tested: `3101450`."), "{readme}");
    assert!(shown.contains("7 more to run") && shown.lines().all(|l| l.chars().count() <= 80), "{shown}");
}

/// Calls of the load clients. The fault of every run here is at 10:00:00.
fn history(repo: &TempDir, id: &str, calls: &[(&str, &str, i64, i64)]) {
    let fault = "2027-01-01T10:00:00Z".parse::<jiff::Timestamp>().unwrap().as_nanosecond();
    let at = |us: i64| i64::try_from(fault).unwrap() + us * 1000;
    let line = |(seq, (op, result, start, end)): (usize, &(&str, &str, i64, i64))| {
        let call = json!({ "run": id, "client": "c1", "seq": seq, "op": op, "start_ns": at(*start),
            "end_ns": at(*end), "result": result, "index": null });
        format!("{call}\n")
    };
    let text: String = calls.iter().enumerate().map(line).collect();
    fs::write(repo.path().join("results").join(id).join("history.jsonl"), text).unwrap();
}

#[test]
fn the_cost_of_strict_mode_is_the_wait_for_a_reply_before_the_fault() {
    let strict = |s: &mut Value| {
        s["strict"] = json!(true);
        s["promises"]["5"] = json!("pass");
    };
    let repo = repo();
    save(&repo, "r-0001", strict);
    // In microseconds, from the fault. Only confirmed writes count, and only those answered before the fault.
    history(
        &repo,
        "r-0001",
        &[
            ("write", "ok", -9_000_000, -8_300_000),
            ("write", "ok", -8_000_000, -7_259_500),
            ("write", "unknown", -7_000_000, -1_000_000),
            ("read", "ok", -7_000_000, -1_000_000),
            ("write", "ok", -500_000, 12_000_000),
        ],
    );
    save(&repo, "r-0002", strict);
    history(&repo, "r-0002", &[("write", "ok", -4_000_000, -2_150_000)]);
    report(&repo, false).unwrap();
    let readme = read(&repo, README);
    let slower = "Strict mode makes replies a little slower, because writes go through a proxy, one at a time. Before \
                  the fault, \
                  a write was confirmed after 741 ms (median) and \
                  [1.9 s](results/r-0002) (worst).";
    assert!(readme.contains(&format!("{slower}\n")), "no run without strict mode to compare with: {readme}");

    // A normal run of any fault is the same until its fault.
    save(&repo, "r-0003", |s| s["fault"] = json!("pause"));
    history(&repo, "r-0003", &[("write", "ok", -4_000_000, -3_995_900), ("write", "ok", -11_000, 0)]);
    report(&repo, false).unwrap();
    let readme = read(&repo, README);
    let without = "Without strict mode, that took 8 ms (median) and [11 ms](results/r-0003) (worst).";
    assert!(readme.contains(&format!("{slower} {without}\n")), "{readme}");

    // A run without any reply to time is named, not left out in silence.
    save(&repo, "r-0004", strict);
    save(&repo, "r-0005", |_| {});
    history(&repo, "r-0005", &[("write", "failed", -10_000, -9_000)]);
    report(&repo, false).unwrap();
    let unknown = "Nobody knows how long it took in [`r-0004`](results/r-0004), [`r-0005`](results/r-0005).";
    let readme = read(&repo, README);
    assert!(readme.contains(&format!("{slower} {without} {unknown}\n")), "{readme}");
}

#[test]
fn a_damaged_history_is_refused() {
    for (text, says) in [
        ("{\"op\":\"write\"}\n", "Line 1 is not in the agreed format"),
        (
            "{\"op\":\"write\",\"start_ns\":5,\"end_ns\":4,\"result\":\"ok\"}\n",
            "Line 1 was answered before it was sent",
        ),
    ] {
        let repo = repo();
        save(&repo, "r-0001", |_| {});
        fs::write(repo.path().join("results/r-0001/history.jsonl"), text).unwrap();
        let before = read(&repo, README);
        let problems = report(&repo, false).unwrap_err();
        assert_eq!(read(&repo, README), before);
        assert_eq!(problems[0].place, "results/r-0001/history.jsonl");
        assert!(problems[0].what.starts_with(says), "{problems:?}");
    }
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
    assert!(readme.contains("Only then does it answer clients. None was in [`r-0003`](results/r-0003).\n"), "{readme}");
}

/// The longest name there is still has a space after it.
#[test]
fn a_mix_that_was_not_planned_is_shown_too() {
    let repo = repo();
    for run in ["r-0001", "r-0002"] {
        save(&repo, run, |s| {
            s["fault"] = json!("pause");
            s["strict"] = json!(true);
            s["data_lost_ms"] = json!(0);
            s["first_confirmed_write_ms"] = json!(15_100);
            s["promises"]["5"] = json!("pass");
        });
    }
    let shown = report(&repo, false).unwrap();
    assert!(shown.contains("  Paused worker program, strict mode  2 of 2 passed\n"), "{shown}");
    assert!(read(&repo, README).contains("| Paused worker program, strict mode | 2 | 2 |"));
}

#[test]
fn only_runs_after_the_freeze_count() {
    let repo = repo();
    fs::create_dir(repo.path().join("results/manual-2026-12-26")).unwrap();
    fs::write(repo.path().join("results/README.md"), "notes").unwrap();
    save(&repo, "r-0001", |s| s["fault_at"] = json!("2026-12-31T18:59:59Z"));
    report(&repo, false).unwrap();
    assert!(read(&repo, README).contains("No counted runs yet."));
    assert!(read(&repo, README).contains("1 run made before it is in `results/`."));

    save(&repo, "r-0002", |s| s["fault_at"] = json!("2026-12-31T19:00:00Z"));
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
        "steps": [{ "step": "suspected", "at": "2027-01-01T10:00:08.790Z" }, { "step": "fencing", "at": "2027-01-01T10:00:10.854Z" }]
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

    recovery["steps"][0]["at"] = json!("2027-01-01T09:59:59Z");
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
    assert!(refused(|s| s["strange"] = json!(["Stored twice."])).contains("log is damaged: Stored twice."));
    assert!(refused(|s| s["reasons"] = json!({ "6": "" })).contains("no such promise"));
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

/// Lifeline's record of a recovery that went well, up to and with this many steps.
fn recovery(steps: usize) -> Value {
    let all = [
        ("suspected", "10.400"),
        ("fencing", "12.400"),
        ("choosing", "12.600"),
        ("retiring", "12.610"),
        ("restoring", "12.700"),
        ("rerouting", "12.900"),
        ("done", "14.300"),
    ];
    let steps: Vec<_> = all[..steps]
        .iter()
        .map(|(step, at)| json!({ "step": step, "at": format!("2027-01-01T10:00:{at}Z") }))
        .collect();
    json!({ "id": "rec_1", "machine": "shop", "from": "worker-0", "to": "worker-1", "result": "done", "steps": steps })
}

/// What `--run` shows of a run, without colour. It has to fit, and colour may add nothing to it.
fn shown(repo: &TempDir, id: &str) -> String {
    let run = one(repo.path(), id, CODE_FREEZE.parse().unwrap()).unwrap();
    let text = run.screen(false);
    assert!(text.lines().all(|line| line.chars().count() <= 80 && line == line.trim_end()), "{text}");
    let coloured = run.screen(true);
    assert!(coloured.contains("\x1b["));
    let mut bare = String::new();
    for (n, part) in coloured.split("\x1b[").enumerate() {
        bare += if n == 0 { part } else { part.split_once('m').unwrap().1 };
    }
    assert_eq!(bare, text);
    text
}

#[test]
fn one_run_is_told_from_the_fault_to_the_verdict() {
    let repo = repo();
    save(&repo, "r-0001", |s| {
        s["first_good_answer_ms"] = json!(14_210);
        s["first_confirmed_write_ms"] = json!(14_930);
        s["writes_confirmed"] = json!(1_041_234);
    });
    write(&repo, "r-0001", "recovery.json", &recovery(7));
    let expected = "\
Run r-0001: a power cut

    0.0 s  the power of worker-0 is cut
   10.4 s  Lifeline finds that worker-0 is dead
   12.4 s  Lifeline cuts the power of worker-0 to be sure
   12.6 s  the power is off. Lifeline picks the newest snapshot
   12.7 s  Lifeline copies its disks, and removes the old record
   12.7 s  Lifeline starts shop on worker-1
   12.9 s  Lifeline sends its traffic to worker-1
   14.3 s  shop answers again
   15.0 s  shop confirms a write again

  1. Bounded loss      kept
  2. No holes          kept
  3. One copy          kept
  4. Automatic return  kept
  5. Strict mode       strict mode was off

PASSED: shop came back by itself after 14.3 s, with its memory.
It lost its last 2.0 s of work. Strict mode prevents that, and it was off.
1,041,234 writes confirmed, seed 7, code 3101450, saved in results/r-0001.
";
    assert_eq!(shown(&repo, "r-0001"), expected);
    assert_eq!(shown(&repo, "results/r-0001/"), expected, "its folder, as a shell completes it");
}

#[test]
fn a_strict_run_says_that_nothing_was_lost() {
    let repo = repo();
    save(&repo, "r-0001", |s| {
        s["strict"] = json!(true);
        s["promises"]["5"] = json!("pass");
    });
    let text = shown(&repo, "r-0001");
    assert!(text.starts_with("Run r-0001: a power cut, in strict mode\n"), "{text}");
    assert!(text.contains("  5. Strict mode       kept\n"), "{text}");
    assert!(text.contains("\nNo confirmed write was lost.\n") && !text.contains("last 2.0 s"), "{text}");
}

#[test]
fn a_failed_run_says_what_broke_and_what_to_do() {
    let repo = repo();
    let fail = |s: &mut Value, broken: &[&str]| {
        s["result"] = json!("fail");
        broken.iter().for_each(|n| s["promises"][*n] = json!("fail"));
    };
    // Every promise that can break, on a run that is too early to count and has lost Lifeline's record.
    save(&repo, "r-0001", |s| {
        s["fault"] = json!("pause");
        s["strict"] = json!(true);
        s["fault_at"] = json!("2026-12-28T10:00:00Z");
        s["first_good_answer_ms"] = json!(41_000);
        fail(s, &["1", "2", "3", "4", "5"]);
    });
    let text = shown(&repo, "r-0001");
    assert_eq!(text.matches("BROKEN: ").count(), 5, "{text}");
    for words in [
        "a frozen worker program, in strict mode",
        "it took 41.0 s, and the limit is 30.0 s",
        "recovery.json is missing",
        "\nFAILED: 5 promises were broken.\n  Next: look in results/r-0001",
        "so it doesn't count.",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(!text.contains("PASSED") && !text.contains("came back by itself"), "{text}");

    // Lifeline did nothing, so there is little to judge.
    save(&repo, "r-0002", |s| {
        for field in ["recovery", "first_good_answer_ms", "first_confirmed_write_ms", "data_lost_ms"] {
            s[field] = Value::Null;
        }
        s["promises"]["1"] = json!("not_run");
        fail(s, &["4"]);
    });
    let text = shown(&repo, "r-0002");
    for words in [
        "Lifeline never started a recovery",
        "NOT CHECKED: there was too little to go on",
        "did not answer again",
        "FAILED: 1 promise was broken.",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }

    // A strict run whose log could not be read, so nobody knows whether a write is missing. The service answered while
    // Lifeline was still at work.
    save(&repo, "r-0005", |s| {
        s["strict"] = json!(true);
        s["first_good_answer_ms"] = json!(12_800);
        fail(s, &["1"]);
    });
    write(&repo, "r-0005", "recovery.json", &recovery(7));
    let text = shown(&repo, "r-0005");
    assert!(text.contains("  5. Strict mode       NOT CHECKED: "), "{text}");
    let times: Vec<_> = text.lines().filter(|line| line.get(7..11) == Some(" s  ")).map(|line| &line[..7]).collect();
    assert!(times.len() == 9 && times.is_sorted(), "{times:?}: {text}");

    // It stopped in the middle, and every name is long.
    save(&repo, "r-0003", |s| {
        s["fault"] = json!("network");
        s["first_good_answer_ms"] = Value::Null;
        s["first_confirmed_write_ms"] = Value::Null;
        fail(s, &["4"]);
    });
    let mut half = recovery(5);
    (half["machine"], half["from"], half["to"]) = (json!("m".repeat(63)), json!("a".repeat(63)), json!("b".repeat(63)));
    write(&repo, "r-0003", "recovery.json", &half);
    let text = shown(&repo, "r-0003");
    assert!(text.contains("cut off from the network") && text.contains("no good answer after that"), "{text}");
    assert!(!text.contains("traffic"), "that step never came: {text}");

    // Something else went wrong.
    save(&repo, "r-0004", |s| fail(s, &[]));
    assert!(shown(&repo, "r-0004").contains("FAILED: no promise was broken, but the run did not finish properly."));
}

/// Quorum's reasons name the write or the time, so they say more than our own words.
#[test]
fn quorums_reasons_are_shown() {
    let repo = repo();
    save(&repo, "r-0001", |s| {
        s["result"] = json!("fail");
        s["promises"]["1"] = json!("fail");
        s["promises"]["3"] = json!("not_run");
        s["reasons"] = json!({
            "1": "Lost 2 of the 40 writes confirmed before the snapshot. The first: write 41 of c3 is missing.",
            "2": "168 writes survived.", "3": "The old worker was never on again.", "4": "After 11.2 s.", "5": "Off."
        });
    });
    save(&repo, "r-0002", |s| {
        s["result"] = json!("fail");
        s["strange"] = json!(["Stored twice: write 3 of c1 at index 17."]);
    });
    // Strict mode was off, so promise 5 is no reason to fail.
    save(&repo, "r-0003", |s| {
        s["result"] = json!("fail");
        s["promises"]["3"] = json!("not_run");
        s["reasons"] = json!({ "3": "The old worker was never on again.", "5": "Strict mode was off." });
    });
    let text = shown(&repo, "r-0001");
    assert!(text.contains("BROKEN: Lost 2 of the 40 writes confirmed before the"), "{text}");
    assert!(text.contains("NOT CHECKED: The old worker was never on again.\n"), "{text}");
    assert!(text.contains("  2. No holes          kept\n"), "a promise that was kept needs no more words: {text}");
    let text = shown(&repo, "r-0002");
    let words = "FAILED: no promise was broken, but the service's log is damaged.\n  In the log: Stored twice: write 3";
    assert!(text.contains(words), "{text}");

    report(&repo, false).unwrap();
    let readme = read(&repo, README);
    for words in [
        "(power cut): promise 1 was broken. Lost 2 of the 40 writes confirmed before the snapshot. The first: write 41 \
         of c3 is missing.\n",
        "(power cut): no promise was broken, but the service's log is damaged. Stored twice: write 3 of c1 at index 17.\n",
        "(power cut): no promise was broken, but not all of them could be checked. The old worker was never on again.\n",
    ] {
        assert!(readme.contains(words), "{words}: {readme}");
    }
    let saved: Value = serde_json::from_str(&read(&repo, EVIDENCE)).unwrap();
    assert_eq!(saved["runs"][0]["reasons"][2], "The old worker was never on again.");
    assert_eq!(saved["runs"][1]["reasons"], json!([null, null, null, null, null]));
    assert_eq!(saved["runs"][1]["strange"][0], "Stored twice: write 3 of c1 at index 17.");
}

#[test]
fn a_run_that_broke_off_is_listed_but_never_counted() {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    let broke_off = |id: &str, why: &str| {
        write(&repo, id, "plan.json", &json!({}));
        fs::write(repo.path().join("results").join(id).join("broke-off.txt"), why).unwrap();
    };
    broke_off("r-0003", "cannot make the machine:\nit took longer than 120 s.\n");
    report(&repo, false).unwrap();
    let readme = read(&repo, README);
    assert!(readme.contains("**1 of 1 run passed.**"), "{readme}");
    let words = "\n\n1 run broke off, so it has no verdict and doesn't count:\n\n\
                 - [`r-0003`](results/r-0003): cannot make the machine: it took longer than 120 s.\n<!-- end";
    assert!(readme.contains(words), "{readme}");

    broke_off("r-0002", "it was stopped by hand\n");
    let shown = report(&repo, false).unwrap();
    assert!(
        shown.contains("\nBroke off, so there is no verdict:\n  r-0002: it was stopped by hand.\n  r-0003:"),
        "{shown}"
    );
    let readme = read(&repo, README);
    assert!(
        readme.contains("\n2 runs broke off, so they have no verdict and don't count:\n\n- [`r-0002`]"),
        "{readme}"
    );
    let saved: Value = serde_json::from_str(&read(&repo, EVIDENCE)).unwrap();
    assert_eq!(saved["broken_off"][0], json!({ "run": "r-0002", "why": "it was stopped by hand" }));
    let problems = one(repo.path(), "r-0002", CODE_FREEZE.parse().unwrap()).unwrap_err();
    assert_eq!(problems[0].what, "It broke off, so it has no verdict: it was stopped by hand.");

    // A verdict counts, whatever else is in the folder. And without any words, nobody knows why there is none.
    save(&repo, "r-0002", |_| {});
    broke_off("r-0003", " \n");
    let problems = report(&repo, false).unwrap_err();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].place, "results/r-0003/summary.json");
    fs::remove_dir_all(repo.path().join("results/r-0003")).unwrap();
    report(&repo, false).unwrap();
    assert!(read(&repo, README).contains("**2 of 2 runs passed.**"));
    let saved: Value = serde_json::from_str(&read(&repo, EVIDENCE)).unwrap();
    assert!(saved.get("broken_off").is_none(), "nothing to say, so the file stays as it was: {saved}");
}

#[test]
fn a_machine_named_after_its_run_is_just_the_machine() {
    let repo = repo();
    save(&repo, "r-0001", |_| {});
    let mut named = recovery(7);
    write(&repo, "r-0001", "recovery.json", &named);
    let text = shown(&repo, "r-0001");
    assert!(text.contains("shop answers again") && text.contains("PASSED: shop came back"), "{text}");
    named["machine"] = json!("r-0001");
    write(&repo, "r-0001", "recovery.json", &named);
    let text = shown(&repo, "r-0001");
    for words in ["Lifeline starts the machine on", "the service answers again", "PASSED: the service came back"] {
        assert!(text.contains(words), "{words}: {text}");
    }
}

#[test]
fn a_run_that_cannot_be_shown_says_why() {
    let repo = repo();
    let why = |id: &str| {
        let problems = one(repo.path(), id, CODE_FREEZE.parse().unwrap()).unwrap_err();
        assert_eq!(problems.len(), 1, "{problems:?}");
        problems[0].to_string()
    };
    fs::create_dir(repo.path().join("results/manual-2026-12-26")).unwrap();
    assert!(why("r-0001").contains("No run is saved yet"));
    save(&repo, "r-0002", |s| s["promises"]["1"] = json!("fail"));
    assert!(why("r-0001").contains("The last one there is `r-0002`"));
    assert!(why("manual-2026-12-26").contains("no run with that name"));
    // It is saved, only somewhere else. "No run with that name" would be wrong.
    fs::create_dir_all(repo.path().join("results/manual-harder-cases/r-0003")).unwrap();
    let harder = why("r-0003");
    assert!(harder.contains("results/manual-harder-cases/r-0003") && harder.contains("harder cases"), "{harder}");
    assert!(why("").contains("no run with that name") && why("..").contains("no run with that name"));
    // A run that contradicts itself is not shown as a result.
    assert!(why("r-0002").contains("`result` is pass, but promise 1 failed"));
}
