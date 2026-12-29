//! Which version a run says it tested.

use std::fs;
use std::path::Path;
use std::process::Command;

use resurgo_quorum::run::tested::commit;

fn git(folder: &Path, words: &[&str]) {
    let who = ["-c", "user.name=test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"];
    let done = Command::new("git").args(who).args(words).current_dir(folder).output().unwrap();
    assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
}

#[test]
fn a_changed_file_makes_it_another_version() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    git(folder, &["init", "--quiet"]);
    fs::create_dir(folder.join("crates")).unwrap();
    fs::write(folder.join("crates/code"), "one").unwrap();
    fs::write(folder.join("README.md"), "no runs").unwrap();
    git(folder, &["add", "."]);
    git(folder, &["commit", "--quiet", "--message", "one"]);
    let version = commit(folder).unwrap();
    assert!(version.len() == 12 && version.chars().all(|c| c.is_ascii_hexdigit()), "{version}");
    // A saved run and the report change nothing about the program, before and after they are committed.
    fs::write(folder.join("results"), "a run").unwrap();
    fs::write(folder.join("README.md"), "1 of 1 run passed").unwrap();
    assert_eq!(commit(folder).unwrap(), version);
    git(folder, &["add", "."]);
    git(folder, &["commit", "--quiet", "--message", "the first run"]);
    assert_eq!(commit(folder).unwrap(), version);
    // A new file can be part of the program before git knows it.
    fs::write(folder.join("crates/more"), "new").unwrap();
    assert_eq!(commit(folder).unwrap(), format!("{version}-dirty"));
    fs::remove_file(folder.join("crates/more")).unwrap();
    // The scripts cut the power, so they count as well.
    fs::create_dir(folder.join("scripts")).unwrap();
    fs::write(folder.join("scripts/power"), "off").unwrap();
    assert_eq!(commit(folder).unwrap(), format!("{version}-dirty"));
    fs::remove_dir_all(folder.join("scripts")).unwrap();
    fs::write(folder.join("crates/code"), "two").unwrap();
    assert_eq!(commit(folder).unwrap(), format!("{version}-dirty"));
    git(folder, &["commit", "--quiet", "--all", "--message", "two"]);
    let next = commit(folder).unwrap();
    assert!(next.len() == 12 && next != version, "{next}");
}

#[test]
fn a_folder_that_is_no_repository_has_no_version() {
    let folder = tempfile::tempdir().unwrap();
    assert!(commit(folder.path()).unwrap_err().to_string().starts_with("git: "));
}
