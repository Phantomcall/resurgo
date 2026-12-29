//! Shows the measurements side by side. It fits in 80 columns.

use std::fmt::Write;

use super::figures::Figures;
use super::measurement::Case;
use super::series::CLIENTS;

const HEAD: &str = "Clients  Case             Writes/s  Lowest-highest   Change    Reply  1 in 100";

/// One line for each case and number of clients.
pub fn table(all: &[Figures]) -> String {
    let Some(first) = all.first() else { return "Nothing is measured yet.\n".into() };
    let mut out = format!(
        "What snapshots cost: {} measurements of {} s each, code {:.7}\n\n{HEAD}\n",
        all.len(),
        first.measurement.measured_ms / 1_000,
        first.measurement.commit
    );
    for clients in CLIENTS {
        let of = |case| Rounds::of(all, clients, case);
        let alone = of(Case::Without);
        for case in Case::ALL {
            let Some(rounds) = of(case) else { continue };
            let change = match (&alone, case) {
                (Some(alone), Case::With | Case::Strict) => {
                    format!("{:+.1}%", (rounds.writes / alone.writes - 1.0) * 100.0)
                }
                _ => "-".into(),
            };
            let range = format!("{}-{}", number(rounds.lowest), number(rounds.highest));
            let (reply, slow) = (format!("{} ms", number(rounds.reply)), format!("{} ms", number(rounds.slow)));
            let (name, writes) = (case.name(), number(rounds.writes));
            let _ =
                writeln!(out, "{clients:>7}  {name:<15}  {writes:>8}  {range:>14}  {change:>7} {reply:>8}  {slow:>8}");
        }
    }
    out + "\nEach number is the middle one of the rounds. Reply is how long a client usually\n\
           waits for a confirmation, and 1 in 100 takes longer than the last column.\n"
}

/// The same case in all rounds.
struct Rounds {
    writes: f64,
    lowest: f64,
    highest: f64,
    reply: f64,
    slow: f64,
}

impl Rounds {
    fn of(all: &[Figures], clients: usize, case: Case) -> Option<Self> {
        let these = all.iter().filter(|one| one.measurement.load.clients == clients && one.measurement.case == case);
        let these: Vec<_> = these.collect();
        let sorted = |what: fn(&Figures) -> f64| {
            let mut values: Vec<_> = these.iter().map(|one| what(one)).collect();
            values.sort_by(f64::total_cmp);
            values
        };
        let writes = sorted(|one| one.writes_per_second);
        Some(Self {
            lowest: *writes.first()?,
            highest: *writes.last()?,
            writes: middle(&writes)?,
            reply: middle(&sorted(|one| one.reply_ms.median))?,
            slow: middle(&sorted(|one| one.reply_ms.p99))?,
        })
    }
}

/// Between two in the middle, it is half way.
fn middle(sorted: &[f64]) -> Option<f64> {
    let half = sorted.len() / 2;
    let upper = *sorted.get(half)?;
    Some(if sorted.len() % 2 == 1 { upper } else { (sorted[half - 1] + upper) / 2.0 })
}

/// Such as 1,234 or 12.3. More digits would claim more than was measured.
pub(super) fn number(value: f64) -> String {
    if value < 99.95 {
        return format!("{value:.1}");
    }
    let digits = format!("{value:.0}");
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}
