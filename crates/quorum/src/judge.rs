//! Decides from the evidence of a run whether Resurgo kept its promises. Each promise has a file of its own.
//!
//! No promise passes without proof. When the evidence could not have shown that it was broken, it is `not_run`.

mod bounded_loss;
mod no_holes;
mod strict_mode;
mod verdict;
mod writes;

pub use verdict::{Outcome, Verdict};

use crate::evidence::Evidence;

/// One verdict for each promise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdicts {
    /// Promise 1.
    pub bounded_loss: Verdict,
    /// Promise 2.
    pub no_holes: Verdict,
    /// Promise 5.
    pub strict_mode: Verdict,
}

pub fn judge(evidence: &Evidence) -> Verdicts {
    let writes = writes::confirmed(evidence);
    let writes = writes.as_deref();
    Verdicts {
        bounded_loss: bounded_loss::check(evidence, writes),
        no_holes: no_holes::check(evidence, writes),
        strict_mode: strict_mode::check(evidence, writes),
    }
}
