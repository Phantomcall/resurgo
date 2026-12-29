//! What the `quorum` command says when something is missing. It has to say what to do next, on any terminal.

use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

/// A home without a cluster, or with what looks like one. Nothing in it can be asked.
fn home(cluster: bool) -> TempDir {
    let home = tempfile::tempdir().unwrap();
    if cluster {
        for file in ["cluster/virtax/.virtax-state/api-key", ".local/bin/vx"] {
            let file = home.path().join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "").unwrap();
        }
    }
    home
}

/// What it says, as one line, because where it is broken depends on how long the paths are.
fn said(home: &Path, words: &[&str]) -> String {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = Command::new(env!("CARGO_BIN_EXE_quorum")).args(words).current_dir(root).env("HOME", home).output();
    let out = out.unwrap();
    assert_eq!(out.status.code(), Some(2), "there is no verdict: {out:?}");
    let text = String::from_utf8(out.stderr).unwrap();
    for line in text.lines() {
        // Only a path may be longer, because it is never broken.
        assert!(line.chars().count() <= 80 || !line.trim().contains(' '), "{line}");
    }
    assert!(text.lines().any(|line| line.starts_with("Next: ")), "{words:?}: {text}");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn without_a_cluster_it_says_how_to_get_one() {
    let home = home(false);
    let cluster = home.path().join("cluster");
    let expected = format!(
        "Error: there is no test cluster in {} Next: scripts/build.sh builds one. If you have one already, say where \
         it is with --cluster",
        cluster.display()
    );
    let commands: [&[&str]; 5] =
        [&["demo"], &["run", "--fault", "power"], &["replay", "r-1"], &["clean", "r-1"], &["cost"]];
    for words in commands {
        assert_eq!(said(home.path(), words), expected, "{words:?}");
    }
}

#[test]
fn each_wrong_word_has_its_own_answer() {
    let home = home(true);
    let elsewhere = home.path().display().to_string();
    let cases: [(&[&str], &str, &str); 6] = [
        (&["--root", &elsewhere, "demo"], "is not the repository's folder", "go there, or say where it is with --root"),
        (&["--root", "/nowhere", "demo"], "cannot find /nowhere", "say with --root where the repository is"),
        (&["replay", "r-1"], "there is no run r-1 in", "ls results/ shows the saved ones"),
        (&["clean", "r-1"], "there is no run r-1 in", "ls results/ shows the saved ones"),
        (
            &["run", "--fault", "power", "--then", "old-worker-returns"],
            "--then old-worker-returns can't follow --fault power",
            "quorum run --fault network --then old-worker-returns",
        ),
        (&["clean", "../x"], "\"../x\" is not a run's name", "ls results/ shows the saved ones"),
    ];
    for (words, what, next) in cases {
        let said = said(home.path(), words);
        assert!(said.contains(what) && said.ends_with(&format!("Next: {next}")), "{words:?}: {said}");
    }
    fs::remove_file(home.path().join(".local/bin/vx")).unwrap();
    assert!(said(home.path(), &["demo"]).contains("virtax's own program is not in "));
}
