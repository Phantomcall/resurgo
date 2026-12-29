//! Saves runs, reads them back, and shows them to the report. Then damages their files in one way each.

mod damaged;
mod folder;
mod outcome;
mod plan;
mod saved;
mod second;

/// The good runs that the judge is tested with, and the ways to break them.
#[path = "../judge/run.rs"]
#[allow(dead_code)]
mod run;
