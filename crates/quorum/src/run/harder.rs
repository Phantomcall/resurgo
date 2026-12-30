//! The harder cases: a second thing goes wrong in the middle of the recovery. This is what the plan says about it, and
//! `second` does it.

use anyhow::{Result, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};

use super::plan::{Fault, mix};

/// What else goes wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, ValueEnum)]
#[serde(rename_all = "kebab-case")]
pub enum Event {
    /// Lifeline is killed, and starts again a second later.
    LifelineDies,
    /// The worker that is getting the new copy loses its power too. Then a person turns the first one on again.
    NewWorkerDies,
    /// The network or the program of the old worker works again, just when Lifeline is about to cut its power.
    OldWorkerReturns,
}

/// What the second event waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Moment {
    /// Lifeline suspects that the old worker is dead. It cuts its power 2 seconds later if virtax said so, and 2.5 seconds
    /// later if the worker doesn't answer.
    Suspected,
    /// The two steps of Lifeline's that take long enough to be hit.
    Restoring,
    Rerouting,
}

/// The second event, as it is planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Second {
    pub event: Event,
    pub once: Moment,
    /// How long after that.
    pub after_ms: u64,
}

impl Event {
    /// The faults that it can follow. A worker whose power was cut can't come back in time: it needs 17 seconds to start.
    fn follows(self) -> &'static [Fault] {
        match self {
            Self::LifelineDies | Self::NewWorkerDies => &[Fault::Power],
            Self::OldWorkerReturns => &[Fault::Network, Fault::Pause],
        }
    }
}

impl Second {
    /// The seed decides about this moment too, and not in step with the first one. An error if the event can't follow that
    /// fault.
    pub fn new(event: Event, fault: Fault, seed: u64) -> Result<Self> {
        ensure!(
            event.follows().contains(&fault),
            "--then {0} can't follow --fault {1}\nNext: quorum run --fault {2} --then {0}",
            word(event),
            word(fault),
            word(event.follows()[0])
        );
        let chance = mix(!seed);
        // A step takes from 0.3 to 1.4 seconds, so this is well inside.
        let in_a_step = chance / 2 % 251;
        let (once, after_ms) = match event {
            Event::LifelineDies if chance.is_multiple_of(2) => (Moment::Restoring, in_a_step),
            Event::LifelineDies => (Moment::Rerouting, in_a_step),
            Event::NewWorkerDies => (Moment::Restoring, in_a_step),
            Event::OldWorkerReturns => (Moment::Suspected, chance % 1_501),
        };
        Ok(Self { event, once, after_ms })
    }
}

/// What a person types for it.
fn word(value: impl ValueEnum) -> String {
    value.to_possible_value().map(|value| value.get_name().to_owned()).unwrap_or_default()
}

impl Moment {
    /// Lifeline's own word for the step. `None` if it comes before the first one, when there is no record yet.
    pub(super) fn step(self) -> Option<&'static str> {
        match self {
            Self::Suspected => None,
            Self::Restoring => Some("restoring"),
            Self::Rerouting => Some("rerouting"),
        }
    }
}
