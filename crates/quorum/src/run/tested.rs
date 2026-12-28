//! What is being tested: this version of Resurgo, built from this repository.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, ensure};

/// Builds Lifeline, which is quick when nothing changed. An old program under the name of a new version would make the
/// whole run worthless.
pub fn build(root: &Path) -> Result<()> {
    // `cargo run` says where it is. It isn't always in the PATH.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.args(["build", "--release", "--locked", "--quiet", "--package", "resurgo-lifeline"]).current_dir(root);
    let built = command.status().context("cannot start cargo")?;
    ensure!(built.success(), "cannot build Lifeline");
    Ok(())
}

/// The commit, such as "332681c0a1b2", with "-dirty" behind it if files were changed since.
pub fn commit(root: &Path) -> Result<String> {
    let git = |words: &[&str]| {
        let said = Command::new("git").args(words).current_dir(root).output().context("cannot start git")?;
        ensure!(said.status.success(), "git: {}", String::from_utf8_lossy(&said.stderr).trim());
        Ok(String::from_utf8_lossy(&said.stdout).trim().to_owned())
    };
    let commit = git(&["rev-parse", "--short=12", "HEAD"])?;
    // Saved runs are new files, so those don't count.
    let changed = git(&["status", "--porcelain", "--untracked-files=no"])?;
    Ok(if changed.is_empty() { commit } else { format!("{commit}-dirty") })
}
