//! Shows how a harder case ended. The report leaves these runs out, so Quorum has to show them itself.

use super::fit::fit;
use super::harder::Event;
use super::plan::{Fault, Plan};
use super::say::{Tone, paint};
use crate::judge::{Judgement, Outcome};

const PROMISES: [&str; 5] = ["Bounded loss", "No holes", "One copy", "Automatic return", "Strict mode"];

/// What happened, each promise with its reason, and the verdict. `place` is the folder of the run.
pub fn screen(plan: &Plan, judged: &Judgement, place: &str) -> String {
    let strict = if plan.strict { ", in strict mode" } else { "" };
    let mut out = paint(Tone::Strong, &fit(&format!("Run {}: {}{strict}", plan.run, story(plan)), 0)) + "\n\n";
    for (number, (name, verdict)) in (1..).zip(PROMISES.iter().zip(&judged.promises)) {
        let (tone, word) = match verdict.outcome {
            Outcome::Pass => (Tone::Good, "kept"),
            Outcome::Fail => (Tone::Bad, "BROKEN"),
            Outcome::NotRun => (Tone::Strong, "not judged"),
        };
        // The colour comes last, because it would count as part of the line's length.
        let line = fit(&format!("  {number}. {name:<18}{word}: {}", verdict.reason), 23);
        out += &line.replacen(word, &paint(tone, word), 1);
        out.push('\n');
    }
    for damage in &judged.strange {
        out += &fit(&format!("  In the log: {damage}"), 14);
        out.push('\n');
    }
    out += &match judged.passed {
        true => paint(Tone::Good, "\nPASSED: every promise that could be judged was kept."),
        false => paint(Tone::Bad, "\nFAILED. Keep the run: failed ones are shown, never removed."),
    };
    let numbers = judged.numbers;
    let lost = numbers.data_lost_ms.map_or("unknown".into(), |ms| format!("{:.1} s", ms as f64 / 1_000.0));
    let about = format!(
        "{} writes confirmed, work lost: {lost}, seed {}, code {:.7}, saved in {place}. A harder case never counts as one \
         of the published runs.",
        numbers.writes_confirmed, plan.seed, plan.commit
    );
    out + "\n" + &fit(&about, 0) + "\n"
}

/// Such as "the power of worker-0 is cut, and then Lifeline dies".
fn story(plan: &Plan) -> String {
    let worker = &plan.worker;
    let first = match plan.fault {
        Fault::Power => format!("the power of {worker} is cut"),
        Fault::Network => format!("{worker} is cut off from the network"),
        Fault::Pause => format!("virtax's worker program is frozen on {worker}"),
    };
    let then = plan.second.map_or("nothing more", |second| match second.event {
        Event::LifelineDies => "Lifeline dies",
        Event::NewWorkerDies => "the new worker dies",
        Event::OldWorkerReturns => "the old worker returns",
    });
    format!("{first}, and then {then}")
}
