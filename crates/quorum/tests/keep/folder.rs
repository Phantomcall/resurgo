//! A run's folder: made once, found again, and never written over.

use std::io::Write;

use resurgo_quorum::keep::Folder;

#[test]
fn a_saved_run_is_never_written_over() {
    let root = tempfile::tempdir().unwrap();
    let folder = Folder::create(root.path(), "r-1").unwrap();
    folder.write(Folder::PLAN, "the first").unwrap();
    let again = format!("{:#}", Folder::create(root.path(), "r-1").unwrap_err());
    assert!(again.starts_with("cannot make ") && again.contains("exists"), "{again}");
    let found = Folder::open(root.path(), "r-1").unwrap();
    assert_eq!(found.read(Folder::PLAN).unwrap().as_deref(), Some("the first"));
    assert_eq!(found.read(Folder::SUMMARY).unwrap(), None);
}

/// So have the measurements of what snapshots cost.
#[test]
fn a_measurement_is_saved_apart() {
    let root = tempfile::tempdir().unwrap();
    let folder = Folder::create_cost(root.path(), "r-1").unwrap();
    assert_eq!(folder.path(Folder::COST), root.path().join("results/manual-snapshot-cost/r-1/cost.json"));
    assert_eq!(Folder::open(root.path(), "r-1").unwrap().place(root.path()), "results/manual-snapshot-cost/r-1");
}

/// The harder cases have a folder that the report skips. A run is found in either.
#[test]
fn a_harder_case_is_saved_apart() {
    let root = tempfile::tempdir().unwrap();
    let folder = Folder::create_harder(root.path(), "r-1").unwrap();
    assert_eq!(folder.path(Folder::PLAN), root.path().join("results/manual-harder-cases/r-1/plan.json"));
    let found = Folder::open(root.path(), "r-1").unwrap();
    assert_eq!(found.place(root.path()), "results/manual-harder-cases/r-1");
    Folder::create(root.path(), "r-2").unwrap();
    assert_eq!(Folder::open(root.path(), "r-2").unwrap().place(root.path()), "results/r-2");
}

#[test]
fn a_run_that_is_not_there_is_named() {
    let root = tempfile::tempdir().unwrap();
    let said = Folder::open(root.path(), "r-2").unwrap_err().to_string();
    assert!(said.starts_with("there is no run r-2 in "), "{said}");
}

/// A name is part of a path, so it must not lead anywhere else.
#[test]
fn only_a_runs_name_is_a_name() {
    let root = tempfile::tempdir().unwrap();
    for name in ["", "r-", "x-1", "r-../..", "r-1/..", "../r-1", "r-1 2", "r-A", "manual-2026-12-26"] {
        let said = Folder::create(root.path(), name).unwrap_err().to_string();
        assert!(said.contains("is not a run's name"), "{name:?}: {said}");
        assert!(Folder::open(root.path(), name).is_err(), "{name:?}");
    }
    assert!(!root.path().join("results").exists(), "a wrong name left something behind");
}

/// A run writes its lines as they come, so they are there even if it breaks off.
#[test]
fn lines_are_added_to_a_new_file_only() {
    let root = tempfile::tempdir().unwrap();
    let folder = Folder::create(root.path(), "r-1").unwrap();
    let mut out = folder.lines(Folder::PROBE).unwrap();
    writeln!(out, "one").unwrap();
    writeln!(out, "two").unwrap();
    assert_eq!(folder.read(Folder::PROBE).unwrap().as_deref(), Some("one\ntwo\n"));
    assert!(folder.lines(Folder::PROBE).is_err());
}
