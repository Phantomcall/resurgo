use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use jiff::Timestamp;
use resurgo_report::{CODE_FREEZE, EVIDENCE, Options, README, run};

/// Rebuild the README's results and the evidence view's data from the saved runs.
#[derive(Parser)]
#[command(name = "resurgo-report")]
struct Args {
    /// The repository's folder
    #[arg(long, default_value = ".")]
    root: PathBuf,
    /// Runs count towards the results from this time on
    #[arg(long, default_value = CODE_FREEZE)]
    counted_from: Timestamp,
    /// Change nothing, and fail if the files are out of date
    #[arg(long)]
    check: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let check = args.check;
    match run(&Options { root: args.root, counted_from: args.counted_from, check }) {
        Ok(summary) => {
            println!("{summary}");
            println!("{} {README} and {EVIDENCE}", if check { "Up to date:" } else { "Wrote" });
            ExitCode::SUCCESS
        }
        Err(problems) => {
            let count = if problems.len() == 1 { "1 problem".into() } else { format!("{} problems", problems.len()) };
            eprintln!("{count}. Nothing was written.\n");
            for problem in problems {
                eprintln!("  {problem}\n");
            }
            ExitCode::FAILURE
        }
    }
}
