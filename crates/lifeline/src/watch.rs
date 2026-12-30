//! Lifeline's own eyes on the workers. Virtax calls a worker dead only after it has said nothing for 15 seconds or more.
//! Lifeline asks each server itself, five times a second, and does not wait for that.
//!
//! - **The power switch says it is off.** Then there is no doubt, and nothing to wait for. It is asked as soon as a
//!   server has missed a few answers.
//! - **The server says nothing for `silent_after`.** It may be cut off, frozen or without power. Lifeline then acts as if
//!   virtax had called it dead: it cuts the power, makes sure of that, and only then starts another copy.
//!
//! A wrong guess can cost a healthy server its power, but never makes two copies. So silence only counts for a server
//! that has answered before, and only for as long as another one does answer: if all are silent, the fault is ours. And
//! just before a silent server is called dead, it is asked once on another port, in case only its firewall has changed.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::{Instant, sleep_until};

use crate::cluster::{Cluster, Worker};
use crate::power::{Power, PowerState};
use crate::recover::Context;

const EVERY: Duration = Duration::from_millis(200);
/// For one answer. Within a cluster it takes about a millisecond.
pub const ANSWERS: Duration = Duration::from_millis(300);
/// After this much silence the power switch is asked.
const QUIET: Duration = Duration::from_millis(500);
/// After this much silence there is no hurry any more. A real server's power controller does not like many questions.
const LONG: Duration = Duration::from_secs(10);
const SELDOM: Duration = Duration::from_secs(5);
/// A server that has never answered for so long may be behind a firewall, and somebody should know.
const NEVER: Duration = Duration::from_secs(20);
/// If this task itself stood still for longer, the silence says nothing about the server.
const STALL: Duration = Duration::from_millis(500);
/// A server that answers has done so within this time: one question comes every 200 ms, and may take 300.
const RECENT: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sight {
    Answers,
    /// For a moment, which may be nothing. Its power is on.
    Quiet,
    /// The power switch says so.
    Off,
    Silent,
}

#[derive(Clone, Copy)]
struct Seen {
    sight: Sight,
    answered: Instant,
}

/// What Lifeline sees of each worker that has ever answered it.
#[derive(Default)]
pub struct Watch {
    seen: Mutex<BTreeMap<String, Seen>>,
    /// Woken when a worker is found dead.
    pub found: Notify,
}

impl Watch {
    fn seen(&self) -> MutexGuard<'_, BTreeMap<String, Seen>> {
        self.seen.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answers(&self, worker: &str) {
        let seen = Seen { sight: Sight::Answers, answered: Instant::now() };
        let before = self.seen().insert(worker.to_owned(), seen);
        match before.map(|before| before.sight) {
            None => tracing::debug!(worker, "watching the server"),
            Some(Sight::Answers) => {}
            Some(Sight::Quiet) => tracing::warn!(worker, "false alarm: the server answers again"),
            Some(Sight::Off | Sight::Silent) => tracing::info!(worker, "the server answers again"),
        }
    }

    fn another_answers(&self, worker: &str) -> bool {
        self.seen().iter().any(|(name, seen)| name != worker && seen.answered.elapsed() <= RECENT)
    }

    /// It is not dead yet. If it was called that before, this changes nothing.
    fn is_quiet(&self, worker: &str) {
        if let Some(seen) = self.seen().get_mut(worker)
            && seen.sight == Sight::Answers
        {
            seen.sight = Sight::Quiet;
            tracing::warn!(worker, "suspected: the server has stopped answering");
        }
    }

    /// Stays until the server answers again.
    fn is_dead(&self, worker: &str, sight: Sight) {
        let before = self.seen().get_mut(worker).map(|seen| std::mem::replace(&mut seen.sight, sight));
        if before == Some(sight) {
            return;
        }
        match sight {
            Sight::Answers | Sight::Quiet => return,
            Sight::Off => tracing::warn!(worker, "the server does not answer, and its power is off"),
            Sight::Silent => tracing::warn!(worker, "the server has not answered for too long"),
        }
        self.found.notify_one();
    }

    /// Only virtax's word counts for this one, until it answers again.
    fn forget(&self, worker: &str) {
        self.seen().remove(worker);
    }

    /// What virtax says of the workers, corrected by what Lifeline sees itself.
    pub fn correct(&self, mut workers: Vec<Worker>) -> Vec<Worker> {
        let seen = self.seen();
        for worker in &mut workers {
            let dead = seen.get(&worker.name).is_some_and(|seen| matches!(seen.sight, Sight::Off | Sight::Silent));
            if dead {
                worker.alive = false;
                worker.certain = true;
            }
        }
        workers
    }
}

/// Asks one server again and again, until this is aborted.
pub async fn follow<C: Cluster, P: Power>(context: Arc<Context<C, P>>, worker: String, address: String) {
    let watch = &context.watch;
    // An earlier server may have had the same name.
    watch.forget(&worker);
    let silent_after = context.config.silent_after;
    // The last answer, and since when its silence counts.
    let mut last: Option<(Instant, Instant)> = None;
    let mut next = Instant::now();
    // When to ask the power switch, if the server is silent then.
    let mut look_closer_at = next;
    let mut say_never_at = Some(next + NEVER);
    loop {
        sleep_until(next).await;
        let asked = Instant::now();
        // If this question gets no answer either, the silence has lasted too long. A live server answers on the other port
        // then, and is not asked there again: its SSH server would take that for an attack.
        let last_chance = last.is_some_and(|(_, counts_from)| asked + ANSWERS - counts_from >= silent_after);
        let (answers, elsewhere) = tokio::join!(context.cluster.answers(&address), async {
            last_chance && context.cluster.answers_elsewhere(&address).await
        });
        let now = Instant::now();
        if answers {
            last = Some((now, now));
            look_closer_at = now;
            watch.answers(&worker);
        } else if last.is_none() {
            if say_never_at.is_some_and(|at| now >= at) {
                say_never_at = None;
                tracing::warn!(
                    worker,
                    port = context.config.watch_port,
                    "the server has never answered Lifeline, so only virtax says when it is dead. If it is on, set \
                     watch_port to a port that its firewall lets through"
                );
            }
        } else if elsewhere {
            tracing::warn!(
                worker,
                port = context.config.watch_port,
                "the server is there, but no longer answers on this port, so only virtax says when it is dead. Did its \
                 firewall change? Let this port through, or set watch_port to one that it lets through"
            );
            watch.forget(&worker);
            (last, say_never_at) = (None, None);
        } else if asked - next > STALL || now - asked > ANSWERS + STALL {
            last = last.map(|_| (now, now));
        } else if let Some((answered, counts_from)) = &mut last
            && now - *answered >= QUIET
        {
            if !watch.another_answers(&worker) {
                *counts_from = now;
            }
            let silent = last_chance && now - *counts_from >= silent_after;
            if now >= look_closer_at {
                if context.power.status(&worker).await == PowerState::Off {
                    watch.is_dead(&worker, Sight::Off);
                } else if silent {
                    watch.is_dead(&worker, Sight::Silent);
                } else {
                    watch.is_quiet(&worker);
                }
                if now - *answered >= LONG {
                    look_closer_at = now + SELDOM;
                }
            }
        }
        next = (asked + EVERY).max(Instant::now());
    }
}
