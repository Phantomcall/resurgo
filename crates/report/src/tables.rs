//! The words and tables: one version for the README, one for the terminal.

use std::fmt::Write;

use jiff::Timestamp;

use crate::{
    Problem, README,
    read::{BrokenOff, Fault, Outcome, Run, Saved},
    stats::{Spread, seconds, spread, wait},
};

const START: &str = "<!-- results: written by `cargo run -p resurgo-report`, don't edit by hand -->";
const END: &str = "<!-- end of results -->";

/// The tests we promised: ten of each.
const GROUPS: [(Fault, bool, &str); 4] = [
    (Fault::Power, false, "Power cut"),
    (Fault::Network, false, "Network cut"),
    (Fault::Pause, false, "Paused worker program"),
    (Fault::Power, true, "Power cut, strict mode"),
];
const WANTED: usize = 10;

pub const PROMISES: [&str; 5] = ["Bounded loss", "No holes", "One copy", "Automatic return", "Strict mode"];

fn group_name(run: &Run) -> String {
    let fault = GROUPS.iter().find(|g| g.0 == run.fault && !g.1).map_or("", |g| g.2);
    if run.strict { format!("{fault}, strict mode") } else { fault.to_owned() }
}

/// The four groups we promised, then any other mix that was run, so no run is left out.
fn groups<'a>(runs: &[&'a Run]) -> Vec<(String, Vec<&'a Run>)> {
    let mut groups: Vec<_> = GROUPS.iter().map(|g| (g.2.to_owned(), Vec::new())).collect();
    for run in runs {
        let name = group_name(run);
        match groups.iter_mut().find(|g| g.0 == name) {
            Some(group) => group.1.push(*run),
            None => groups.push((name, vec![*run])),
        }
    }
    groups
}

fn runs_word(n: usize) -> String {
    if n == 1 { "1 run".into() } else { format!("{n} runs") }
}

fn or(value: Option<u64>, missing: &str) -> String {
    value.map_or_else(|| missing.to_owned(), seconds)
}

pub fn section(saved: &Saved, counted_from: Timestamp) -> String {
    let mut out = results(&saved.runs, counted_from);
    out.push_str(&broken_off(&saved.broken_off));
    out
}

/// The runs without a verdict. Leaving them out would look as if we hid them.
fn broken_off(runs: &[BrokenOff]) -> String {
    if runs.is_empty() {
        return String::new();
    }
    let (they, count) = if runs.len() == 1 { ("it has", "doesn't") } else { ("they have", "don't") };
    let mut out = format!("\n{} broke off, so {they} no verdict and {count} count:\n\n", runs_word(runs.len()));
    for BrokenOff { run, why } in runs {
        let _ = writeln!(out, "- [`{run}`](results/{run}): {why}.");
    }
    out
}

fn results(all: &[Run], counted_from: Timestamp) -> String {
    let runs: Vec<_> = all.iter().filter(|r| r.counted).collect();
    let practice = all.len() - runs.len();
    let from = counted_from.strftime("%-d %B %Y, %H:%M UTC");
    let mut out = String::new();

    if runs.is_empty() {
        let _ = write!(out, "No counted runs yet. Only runs made after the code freeze ({from}) count.");
        if practice > 0 {
            let _ = write!(
                out,
                " {} made before it {} in `results/`.",
                runs_word(practice),
                if practice == 1 { "is" } else { "are" }
            );
        }
        out.push('\n');
        return out;
    }

    let passed = runs.iter().filter(|r| r.passed()).count();
    let _ = write!(
        out,
        "**{passed} of {} passed.** These are all the runs made after the code freeze ({from}).",
        runs_word(runs.len())
    );
    if practice > 0 {
        let _ = write!(
            out,
            " {} made before it {} not counted.",
            runs_word(practice),
            if practice == 1 { "is" } else { "are" }
        );
    }
    out.push_str("\n\n");

    out.push_str("| Fault | Runs | Passed | Back after (median) | Back after (worst) | Data lost (median) | Data lost (worst) |\n");
    out.push_str("|---|---|---|---|---|---|---|\n");
    for (name, runs) in groups(&runs) {
        let (Some(back), Some(lost)) =
            (spread(runs.iter().map(|r| r.first_good_answer_ms)), spread(runs.iter().map(|r| r.data_lost_ms)))
        else {
            let _ = writeln!(out, "| {name} | 0 | | | | | |");
            continue;
        };
        let passed = runs.iter().filter(|r| r.passed()).count();
        // Nothing lost is not a time, and no run is the worst at it.
        let none = |ms, else_: String| if ms == Some(0) { "none".into() } else { else_ };
        let _ = writeln!(
            out,
            "| {name} | {} | {passed} | {} | {} | {} | {} |",
            runs.len(),
            or(back.median, "never"),
            worst(&runs, &back, "never", |r| r.first_good_answer_ms),
            none(lost.median, or(lost.median, "not known")),
            none(lost.worst, worst(&runs, &lost, "not known", |r| r.data_lost_ms)),
        );
    }
    out.push_str(
        "\n“Back after” is the time from the fault to the first good answer. “Data lost” is the time from the last \
         confirmed write that survived to the fault. After a pause, the old copy can go on confirming writes, and then \
         it is the time to the last of those. “None” means that no confirmed write was lost. Each worst time links to its \
         run.\n\n",
    );
    out.push_str(&strict_writes(&runs));
    out.push_str(&strict_cost(&runs));

    out.push_str("| Promise | Kept | Broken | Not checked |\n|---|---|---|---|\n");
    for (n, name) in PROMISES.iter().enumerate() {
        // Promise 5 only applies in strict mode.
        let count = |outcome| runs.iter().filter(|r| (n != 4 || r.strict) && r.promises[n] == outcome).count();
        let _ = writeln!(
            out,
            "| {}. {name} | {} | {} | {} |",
            n + 1,
            count(Outcome::Pass),
            count(Outcome::Fail),
            count(Outcome::NotRun)
        );
    }
    out.push('\n');

    if passed == runs.len() {
        out.push_str("No counted run failed.\n");
    } else {
        out.push_str("Failed runs:\n\n");
        for run in runs.iter().filter(|r| !r.passed()) {
            let _ = writeln!(out, "- {} ({}): {}", link(run), group_name(run).to_lowercase(), why(run));
        }
    }

    let mut commits: Vec<_> = runs.iter().map(|r| short(&r.commit)).collect();
    commits.sort_unstable();
    commits.dedup();
    let _ =
        writeln!(out, "\nCode tested: {}.", commits.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", "));
    out
}

/// How long clients in strict mode wait. The first good answer is only a read by the probe, and it can come earlier.
fn strict_writes(runs: &[&Run]) -> String {
    let (again, never): (Vec<&Run>, Vec<&Run>) =
        runs.iter().filter(|r| r.strict).partition(|r| r.first_confirmed_write_ms.is_some());
    if again.is_empty() && never.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "In strict mode, the new copy first hears again every write that came after its snapshot. Only then does it answer \
         clients.",
    );
    if let Some(after) = spread(again.iter().map(|r| r.first_confirmed_write_ms)) {
        let _ = write!(
            out,
            " The first one after the fault was confirmed after {} (median) and {} (worst).",
            or(after.median, "never"),
            worst(&again, &after, "never", |r| r.first_confirmed_write_ms),
        );
    }
    if !never.is_empty() {
        let names: Vec<_> = never.iter().map(|r| link(r)).collect();
        let _ = write!(out, " None was in {}.", names.join(", "));
    }
    out.push_str("\n\n");
    out
}

/// What strict mode costs while nothing is wrong: how long a write waits for its reply, with and without it. The time
/// before the fault is the same in every kind of run, so all of them count.
fn strict_cost(runs: &[&Run]) -> String {
    let (strict, normal): (Vec<&Run>, Vec<&Run>) = runs.iter().partition(|r| r.strict);
    if strict.is_empty() {
        return String::new();
    }
    let mut out =
        String::from("Strict mode makes replies a little slower, because writes go through a proxy, one at a time.");
    if let Some(waited) = waited(&strict) {
        let _ = write!(out, " Before the fault, a write was confirmed after {waited}.");
    }
    if let Some(waited) = waited(&normal) {
        let _ = write!(out, " Without strict mode, that took {waited}.");
    }
    let unknown: Vec<_> = runs.iter().filter(|r| r.waited_ms.is_empty()).map(|r| link(r)).collect();
    if !unknown.is_empty() {
        let _ = write!(out, " Nobody knows how long it took in {}.", unknown.join(", "));
    }
    out.push_str("\n\n");
    out
}

/// Over all writes of these runs. The worst one links to its run.
fn waited(runs: &[&Run]) -> Option<String> {
    let all = spread(runs.iter().flat_map(|r| r.waited_ms.iter().copied().map(Some)))?;
    let (median, worst) = (all.median?, all.worst?);
    let run = runs.iter().find(|r| r.waited_ms.contains(&worst))?;
    Some(format!("{} (median) and [{}](results/{}) (worst)", wait(median), wait(worst), run.run))
}

fn worst(runs: &[&Run], spread: &Spread, missing: &str, of: impl Fn(&Run) -> Option<u64>) -> String {
    let value = or(spread.worst, missing);
    runs.iter().find(|r| of(r) == spread.worst).map_or(value.clone(), |r| format!("[{value}](results/{})", r.run))
}

fn link(run: &Run) -> String {
    format!("[`{0}`](results/{0})", run.run)
}

pub fn short(commit: &str) -> &str {
    if commit.len() == 40 && commit.is_ascii() { &commit[..7] } else { commit }
}

fn why(run: &Run) -> String {
    let broken = run.with(Outcome::Fail);
    let names: Vec<_> = broken.iter().map(usize::to_string).collect();
    let mut why = match names.as_slice() {
        [] => run.other_cause().into(),
        [one] => format!("promise {one} was broken"),
        [most @ .., last] => format!("promises {} and {last} were broken", most.join(", ")),
    };
    // What was not checked is only worth telling when nothing was broken.
    let told = if broken.is_empty() { run.with(Outcome::NotRun) } else { broken };
    let reasons = told.iter().filter_map(|n| run.reasons[n - 1].as_deref());
    let reasons: Vec<_> = reasons.chain(run.strange.iter().map(String::as_str)).collect();
    for reason in &reasons {
        let _ = write!(why, ". {}", reason.trim_end_matches('.'));
    }
    if !reasons.is_empty() {
        why.push('.');
    }
    why
}

/// Puts the section between its two markers, and leaves the rest of the README alone.
pub fn insert(readme: &str, section: &str) -> Result<String, Problem> {
    let (Some((before, rest)), 1, 1) =
        (readme.split_once(START), readme.matches(START).count(), readme.matches(END).count())
    else {
        return Err(Problem::new(
            README,
            format!("It needs these two lines, once each, around the results:\n    {START}\n    {END}"),
        ));
    };
    let Some((_, after)) = rest.split_once(END) else {
        return Err(Problem::new(README, "The line that ends the results comes before the line that starts them."));
    };
    Ok(format!("{before}{START}\n{section}{END}{after}"))
}

/// Fits 80 columns and uses no colour.
pub fn terminal(saved: &Saved) -> String {
    let counted: Vec<_> = saved.runs.iter().filter(|r| r.counted).collect();
    let mut out = format!(
        "{} counted, {} from before the code freeze",
        runs_word(counted.len()),
        saved.runs.len() - counted.len()
    );
    if saved.manual > 0 {
        let _ = write!(out, ", {} manual folder{} skipped", saved.manual, if saved.manual == 1 { "" } else { "s" });
    }
    out.push_str("\n\n");
    for (name, runs) in groups(&counted) {
        let passed = runs.iter().filter(|r| r.passed()).count();
        let score = if runs.is_empty() { "none yet".into() } else { format!("{passed} of {} passed", runs.len()) };
        let _ = write!(out, "  {name:<35} {score}");
        if GROUPS.iter().any(|g| g.2 == name) && runs.len() < WANTED {
            let _ = write!(out, ", {} more to run", WANTED - runs.len());
        }
        out.push('\n');
    }
    let failed: Vec<_> = counted.iter().filter(|r| !r.passed()).collect();
    if !failed.is_empty() {
        out.push_str("\nFailed:\n");
        for run in failed {
            let _ = writeln!(out, "  {}: {}", run.run, why(run));
        }
    }
    if !saved.broken_off.is_empty() {
        out.push_str("\nBroke off, so there is no verdict:\n");
        for BrokenOff { run, why } in &saved.broken_off {
            let _ = writeln!(out, "  {run}: {why}.");
        }
    }
    out
}
