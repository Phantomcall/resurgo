//! Reads the runs saved in `results/` and rebuilds two things from them: the results section of
//! the README, and the data behind the control room's evidence view.
//!
//! No number in either is typed by hand. If any run is broken or incomplete, nothing is written.
//!
//! It also shows one run in the terminal: [`one`] reads it, and [`Run::screen`] is the text.

mod evidence;
mod read;
mod replies;
mod show;
mod stats;
mod tables;

use std::{fmt, fs, path::Path, path::PathBuf};

use jiff::Timestamp;

pub use read::{Fault, Outcome, Run, one};
pub use show::colour;

/// Wednesday 30 December 2026 at 20:00 in Lagos. Only runs made after it count towards the results.
pub const CODE_FREEZE: &str = "2026-12-30T20:00:00+01:00";

pub struct Options {
    /// The repository's folder. Everything below is relative to it.
    pub root: PathBuf,
    pub counted_from: Timestamp,
    /// Change nothing, and fail if the README or the evidence data is out of date.
    pub check: bool,
}

/// Something that stops the report, and what to do about it.
#[derive(Debug, PartialEq, Eq)]
pub struct Problem {
    pub place: String,
    pub what: String,
}

impl Problem {
    fn new(place: impl Into<String>, what: impl Into<String>) -> Self {
        Self { place: place.into(), what: what.into() }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}\n    {}", self.place, self.what)
    }
}

pub const README: &str = "README.md";
pub const EVIDENCE: &str = "web/public/evidence.json";

/// Rebuilds the README's results and the evidence data. Returns a summary for the terminal.
pub fn run(options: &Options) -> Result<String, Vec<Problem>> {
    let saved = read::runs(&options.root.join("results"), options.counted_from)?;

    let readme_path = options.root.join(README);
    let old_readme =
        fs::read_to_string(&readme_path).map_err(|e| vec![Problem::new(README, format!("Can't read it: {e}"))])?;
    let section = tables::section(&saved, options.counted_from);
    let readme = tables::insert(&old_readme, &section).map_err(|p| vec![p])?;
    let evidence = evidence::json(&saved, options.counted_from);

    // Both files are ready before either is touched, so a problem never leaves half a report.
    let files = [(README, readme), (EVIDENCE, evidence)];
    if options.check {
        let stale: Vec<_> = files
            .iter()
            .filter(|(name, new)| fs::read_to_string(options.root.join(name)).ok().as_ref() != Some(new))
            .map(|(name, _)| {
                Problem::new(
                    *name,
                    "Doesn't match the saved runs. Run `cargo run -p resurgo-report`, then commit the change.",
                )
            })
            .collect();
        if !stale.is_empty() {
            return Err(stale);
        }
    } else {
        for (name, new) in &files {
            replace(&options.root.join(name), new)
                .map_err(|e| vec![Problem::new(*name, format!("Can't write it: {e}"))])?;
        }
    }
    Ok(tables::terminal(&saved))
}

/// Writes beside the file and then swaps it in, so a crash can't leave a half-written one.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".new");
    let new = path.with_file_name(name);
    fs::write(&new, text)?;
    fs::rename(new, path)
}
