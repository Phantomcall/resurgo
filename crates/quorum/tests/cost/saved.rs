//! Finding the saved measurements again.

use std::fs;

use resurgo_quorum::keep::Folder;
use resurgo_quorum::run::cost::figures::Figures;
use resurgo_quorum::run::cost::measurement::Case;
use resurgo_quorum::run::cost::saved::saved;
use tempfile::TempDir;

use crate::figures;

fn save(root: &TempDir, run: &str, commit: &str) -> Figures {
    let mut one = figures(Case::With, 8, 10, 4);
    (one.measurement.run, one.measurement.commit) = (run.into(), commit.into());
    Folder::create_cost(root.path(), run).unwrap().write_json(Folder::COST, &one).unwrap();
    one
}

/// Two versions in one table would compare two things at once.
#[test]
fn only_the_newest_version_is_shown() {
    let root = tempfile::tempdir().unwrap();
    assert!(saved(root.path()).unwrap().is_empty());
    let newest = save(&root, "r-20261229-200300", "new");
    save(&root, "r-20261229-200100", "old");
    let second = save(&root, "r-20261229-200200", "new");
    // This one broke off, and these are no measurements.
    Folder::create_cost(root.path(), "r-20261229-200400").unwrap();
    fs::write(root.path().join("results/manual-snapshot-cost/README.md"), "# What snapshots cost").unwrap();
    assert_eq!(saved(root.path()).unwrap(), [second, newest]);
}

#[test]
fn a_damaged_one_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let one = save(&root, "r-1", "new");
    let folder = Folder::create_cost(root.path(), "r-2").unwrap();
    folder.write_json(Folder::COST, &one).unwrap();
    let said = saved(root.path()).unwrap_err().to_string();
    assert!(said.ends_with("cost.json: it belongs to r-1"), "{said}");
    folder.write(Folder::COST, "{}").unwrap();
    assert!(saved(root.path()).unwrap_err().to_string().starts_with("cannot read "));
}
