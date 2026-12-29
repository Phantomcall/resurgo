//! What is being tested: this version of Resurgo, built from this repository.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, ensure};

/// Builds Lifeline and the strict proxy, which is quick when nothing changed. An old program under the name of a new
/// version would make the whole run worthless.
pub fn build(root: &Path) -> Result<()> {
    // `cargo run` says where it is. It isn't always in the PATH.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command.args(["build", "--release", "--locked", "--quiet"]);
    command.args(["--package", "resurgo-lifeline", "--package", "resurgo-proxy"]).current_dir(root);
    let built = command.status();
    let built =
        built.map_err(|error| anyhow!("cannot start cargo: {error}\nNext: install Rust, from https://rustup.rs"))?;
    ensure!(built.success(), "cannot build Lifeline and the strict proxy\nNext: see above what cargo says about it");
    Ok(())
}

/// What decides how a run goes. On the day of the final runs, saved runs are committed and the report writes the README,
/// and neither makes it another version.
const TESTED: [&str; 5] = ["Cargo.lock", "Cargo.toml", "rust-toolchain.toml", "crates", "scripts"];

/// The commit that last changed any of that, such as "332681c0a1b2", with "-dirty" behind it if it was changed since.
pub fn commit(root: &Path) -> Result<String> {
    let git = |words: &[&str]| {
        let said = Command::new("git").args(words).current_dir(root).output().context("cannot start git")?;
        ensure!(said.status.success(), "git: {}", String::from_utf8_lossy(&said.stderr).trim());
        Ok(String::from_utf8_lossy(&said.stdout).trim().to_owned())
    };
    let of_tested = |words: &[&str]| git(&[words, &["--"], &TESTED].concat());
    let commit = of_tested(&["log", "-1", "--abbrev=12", "--format=%h"])?;
    ensure!(!commit.is_empty(), "git: no commit has the code that is tested");
    let changed = of_tested(&["status", "--porcelain"])?;
    Ok(if changed.is_empty() { commit } else { format!("{commit}-dirty") })
}
