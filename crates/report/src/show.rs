//! One saved run in the terminal: what happened, which promises held, and the verdict as the last thing to read.
//! It fits in 80 columns, and says the same without colour.

use std::{fmt::Write, io::IsTerminal};

use crate::{
    read::{Fault, Outcome, Run, Timeline},
    stats::seconds,
    tables::{PROMISES, short},
};

const WIDTH: usize = 80;
/// Without a good answer within this time, promise 4 is broken. See section 5 of the PRD.
const LIMIT_MS: u64 = 30_000;

/// Whether this stream can show colour, and nobody asked for none.
pub fn colour(stream: &impl IsTerminal) -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    stream.is_terminal() && !set("NO_COLOR") && std::env::var_os("TERM").is_none_or(|term| term != "dumb")
}

#[derive(Clone, Copy)]
enum Tone {
    Good,
    Bad,
    Quiet,
    Strong,
}

struct Screen {
    colour: bool,
    out: String,
}

impl Screen {
    fn paint(&self, tone: Tone, text: &str) -> String {
        let code = match tone {
            Tone::Good => "1;32",
            Tone::Bad => "1;31",
            Tone::Quiet => "2",
            Tone::Strong => "1",
        };
        if self.colour { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_owned() }
    }

    /// The label, and the text beside it. Lines that follow start below the text.
    fn beside(&mut self, label: &str, tone: Option<Tone>, text: &str) {
        let indent = label.chars().count();
        for (n, line) in wrap(text, WIDTH - indent).iter().enumerate() {
            let line = tone.map_or_else(|| line.clone(), |tone| self.paint(tone, line));
            let _ =
                if n == 0 { writeln!(self.out, "{label}{line}") } else { writeln!(self.out, "{:indent$}{line}", "") };
        }
    }
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("it starts with one");
        if line.is_empty() {
            line.push_str(word);
        } else if line.chars().count() + 1 + word.chars().count() <= width {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}

/// `4000` becomes `4,000`.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

impl Run {
    /// What `quorum demo` ends with, and `resurgo-report --run <id>`.
    pub fn screen(&self, colour: bool) -> String {
        let mut screen = Screen { colour, out: String::new() };
        let kind = match self.fault {
            Fault::Power => "a power cut",
            Fault::Network => "a network cut",
            Fault::Pause => "a frozen worker program",
        };
        let strict = if self.strict { ", in strict mode" } else { "" };
        screen.beside("", Some(Tone::Strong), &format!("Run {}: {kind}{strict}", self.run));
        screen.out.push('\n');
        for (after_ms, what) in self.story() {
            screen.beside(&format!("  {:>7}  ", seconds(after_ms)), None, &what);
        }
        if let Some(missing) = self.missing() {
            screen.beside(&format!("  {:>7}  ", ""), Some(Tone::Bad), missing);
        }
        screen.out.push('\n');
        for (n, name) in PROMISES.iter().enumerate() {
            let (tone, text) = self.promise(n);
            screen.beside(&format!("  {}. {:<18}", n + 1, name), Some(tone), &text);
        }
        screen.out.push('\n');
        self.verdict(&mut screen);
        let mut from = format!(
            "{} writes confirmed, seed {}, code {}, saved in results/{}.",
            thousands(self.writes_confirmed),
            self.seed,
            short(&self.commit),
            self.run
        );
        if !self.counted {
            from += " It is from before the code freeze, so it doesn't count.";
        }
        screen.beside("", Some(Tone::Quiet), &from);
        screen.out
    }

    /// Everything with a time, in order. The steps are Lifeline's own, and the two answers are what Quorum saw.
    fn story(&self) -> Vec<(u64, String)> {
        let timeline = self.timeline.as_ref();
        let from = timeline.and_then(|one| one.from.as_deref()).unwrap_or("the worker");
        let fault = match self.fault {
            Fault::Power => format!("the power of {from} is cut"),
            Fault::Network => format!("{from} is cut off from the network"),
            Fault::Pause => format!("virtax's worker program is frozen on {from}"),
        };
        let mut story = vec![(0, fault)];
        for step in timeline.iter().flat_map(|one| &one.steps) {
            // The answer that Quorum got says more than Lifeline's word for it.
            if step.step != "done" || self.first_good_answer_ms.is_none() {
                story.push((
                    step.after_ms.max(0).unsigned_abs(),
                    doing(&step.step, timeline, self.named_machine().unwrap_or("the machine")),
                ));
            }
        }
        let machine = self.machine();
        story.extend(self.first_good_answer_ms.map(|ms| (ms, format!("{machine} answers again"))));
        story.extend(self.first_confirmed_write_ms.map(|ms| (ms, format!("{machine} confirms a write again"))));
        story.sort_by_key(|(ms, _)| *ms);
        story
    }

    fn missing(&self) -> Option<&'static str> {
        if self.recovery.is_none() {
            Some("Lifeline never started a recovery")
        } else if self.timeline.is_none() {
            Some("recovery.json is missing, so Lifeline's steps are not shown")
        } else if self.first_good_answer_ms.is_none() {
            Some("there was no good answer after that")
        } else {
            None
        }
    }

    /// Quorum names each run's machine after the run, and that name says nothing here.
    fn machine(&self) -> &str {
        self.named_machine().unwrap_or("the service")
    }

    fn named_machine(&self) -> Option<&str> {
        self.timeline.as_ref().map(|one| one.machine.as_str()).filter(|name| *name != self.run)
    }

    fn promise(&self, n: usize) -> (Tone, String) {
        let broken = match n {
            0 => {
                "a write confirmed before the snapshot is missing or changed, or the machine lost its memory".to_owned()
            }
            1 => "a write survived, but an earlier one of the same client did not".to_owned(),
            2 => "the old copy and the new one both took writes".to_owned(),
            3 => match self.first_good_answer_ms {
                None => "the service did not answer again".to_owned(),
                Some(ms) if ms > LIMIT_MS => format!("it took {}, and the limit is {}", seconds(ms), seconds(LIMIT_MS)),
                Some(_) => "the service did not come back by itself".to_owned(),
            },
            _ => "a confirmed write is missing".to_owned(),
        };
        // Quorum's own reason names the write or the time. Without it, this says what the promise is about.
        let because = |general: String| self.reasons[n].clone().unwrap_or(general);
        match self.promises[n] {
            Outcome::Pass => (Tone::Good, "kept".into()),
            Outcome::Fail => (Tone::Bad, format!("BROKEN: {}", because(broken))),
            Outcome::NotRun if n == 4 && !self.strict => (Tone::Quiet, "strict mode was off".into()),
            Outcome::NotRun => (Tone::Bad, format!("NOT CHECKED: {}", because("there was too little to go on".into()))),
        }
    }

    fn verdict(&self, screen: &mut Screen) {
        if !self.passed() {
            let what = match self.with(Outcome::Fail).len() {
                0 => self.other_cause().to_owned(),
                1 => "1 promise was broken".to_owned(),
                n => format!("{n} promises were broken"),
            };
            screen.beside("", Some(Tone::Bad), &format!("FAILED: {what}."));
            for damage in &self.strange {
                screen.beside("  In the log: ", None, damage);
            }
            screen.beside(
                "  Next: ",
                None,
                &format!(
                    "look in results/{} for the cause. Keep the run: failed ones are shown, never removed.",
                    self.run
                ),
            );
            return;
        }
        let back = self.first_good_answer_ms.map_or_else(String::new, |ms| format!(" after {}", seconds(ms)));
        let good = format!("PASSED: {} came back by itself{back}, with its memory.", self.machine());
        screen.beside("", Some(Tone::Good), &good);
        let lost = match self.data_lost_ms {
            _ if self.strict => "No confirmed write was lost.".to_owned(),
            Some(0) => "It lost no work.".to_owned(),
            Some(ms) => format!("It lost its last {} of work. Strict mode prevents that, and it was off.", seconds(ms)),
            None => "How much work it lost could not be measured.".to_owned(),
        };
        screen.beside("", None, &lost);
    }
}

/// What a step of Lifeline does, so that nobody has to know its name.
fn doing(step: &str, timeline: Option<&Timeline>, machine: &str) -> String {
    let name = |of: fn(&Timeline) -> Option<&str>, or: &'static str| timeline.and_then(of).unwrap_or(or).to_owned();
    match step {
        "suspected" => format!("Lifeline finds that {} is dead", name(|one| one.from.as_deref(), "the worker")),
        "fencing" => format!("Lifeline cuts the power of {} to be sure", name(|one| one.from.as_deref(), "the worker")),
        "choosing" => "the power is off. Lifeline picks the newest snapshot".to_owned(),
        "retiring" => "Lifeline copies its disks, and removes the old record".to_owned(),
        "restoring" => format!("Lifeline starts {machine} on {}", name(|one| one.to.as_deref(), "a healthy worker")),
        "rerouting" => format!("Lifeline sends its traffic to {}", name(|one| one.to.as_deref(), "the new copy")),
        "done" => format!("Lifeline says that {machine} answers"),
        other => other.to_owned(),
    }
}
