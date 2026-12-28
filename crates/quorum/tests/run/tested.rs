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
    fs::write(folder.join("code"), "one").unwrap();
    git(folder, &["add", "code"]);
    git(folder, &["commit", "--quiet", "--message", "one"]);
    let version = commit(folder).unwrap();
    assert!(version.len() == 12 && version.chars().all(|c| c.is_ascii_hexdigit()), "{version}");
    // Saved runs are new files. They change nothing about the program.
    fs::write(folder.join("results"), "a run").unwrap();
    assert_eq!(commit(folder).unwrap(), version);
    fs::write(folder.join("code"), "two").unwrap();
    assert_eq!(commit(folder).unwrap(), format!("{version}-dirty"));
}

#[test]
fn a_folder_that_is_no_repository_has_no_version() {
    let folder = tempfile::tempdir().unwrap();
    assert!(commit(folder.path()).unwrap_err().to_string().starts_with("git: "));
}
