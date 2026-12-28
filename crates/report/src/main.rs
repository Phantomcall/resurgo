use std::{path::PathBuf, process::ExitCode};

use clap::Parser;
use jiff::Timestamp;
use resurgo_report::{CODE_FREEZE, EVIDENCE, Options, Problem, README, colour, one, run};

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
    /// Change nothing, and show this saved run: what happened, and which promises held
    #[arg(long, value_name = "ID", conflicts_with = "check")]
    run: Option<String>,
}

fn main() -> ExitCode {
    let args = Args::parse();
    let check = args.check;
    if let Some(id) = args.run {
        return match one(&args.root, &id, args.counted_from) {
            Ok(run) => {
                print!("{}", run.screen(colour(&std::io::stdout())));
                ExitCode::SUCCESS
            }
            Err(problems) => refuse(&problems, "This run can't be shown."),
        };
    }
    match run(&Options { root: args.root, counted_from: args.counted_from, check }) {
        Ok(summary) => {
            println!("{summary}");
            println!("{} {README} and {EVIDENCE}", if check { "Up to date:" } else { "Wrote" });
            ExitCode::SUCCESS
        }
        Err(problems) => refuse(&problems, "Nothing was written."),
    }
}

fn refuse(problems: &[Problem], so: &str) -> ExitCode {
    let count = if problems.len() == 1 { "1 problem".into() } else { format!("{} problems", problems.len()) };
    eprintln!("{count}. {so}\n");
    for problem in problems {
        eprintln!("  {problem}\n");
    }
    ExitCode::FAILURE
}
