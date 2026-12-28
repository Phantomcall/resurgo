//! Decides from the evidence of a run whether Resurgo kept its promises. Each promise has a file of its own.
//!
//! No promise passes without proof. When the evidence could not have shown that it was broken, it is `not_run`.

mod answers;
mod automatic_return;
mod bounded_loss;
mod no_holes;
mod numbers;
mod one_copy;
mod strange;
mod strict_mode;
mod verdict;
mod writes;

pub use numbers::Numbers;
pub use verdict::{Outcome, Verdict};

use crate::evidence::Evidence;

/// All that is said about one run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judgement {
    /// Promises 1 to 5, in order.
    pub promises: [Verdict; 5],
    /// Damage that no promise is about. Any of it fails the run.
    pub strange: Vec<String>,
    pub numbers: Numbers,
    /// Whether every promise that applies was kept, and nothing strange was found.
    pub passed: bool,
}

pub fn judge(evidence: &Evidence) -> Judgement {
    if let Some(what) = evidence.contradiction() {
        let promises = std::array::from_fn(|_| Verdict::not_run(what));
        return Judgement {
            promises,
            strange: strange::find(evidence),
            numbers: Numbers::none(evidence),
            passed: false,
        };
    }
    let writes = writes::confirmed(evidence, &evidence.calls);
    let writes = writes.as_deref();
    let promises = [
        bounded_loss::check(evidence, writes),
        no_holes::check(evidence, writes),
        one_copy::check(evidence, writes),
        automatic_return::check(evidence),
        strict_mode::check(evidence, writes),
    ];
    let strange = strange::find(evidence);
    // Promise 5 applies only in strict mode.
    let applies = if evidence.strict { &promises[..] } else { &promises[..4] };
    let passed = strange.is_empty() && applies.iter().all(|promise| promise.outcome == Outcome::Pass);
    Judgement { promises, strange, numbers: numbers::measure(evidence, writes), passed }
}
