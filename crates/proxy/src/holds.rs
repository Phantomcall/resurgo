//! The replies being held, and the rules for letting them go. This is where strict mode keeps its promise, so the rules
//! are kept apart from the networking and tested on their own.
//!
//! - A reply is held once the service has answered. At that moment the write is in the service's memory.
//! - `starting(n)` comes before snapshot n begins. It gives the number n to every held reply that has none yet. Those
//!   writes were made before the snapshot began, so the snapshot covers them. A reply that arrives later gets no
//!   number from it.
//! - `ready(n)` comes once snapshot n is in shared storage. It releases every reply numbered n or lower: a later
//!   snapshot covers everything an earlier one did. A reply without a number is never released.
//! - `recovered` means another copy may have taken over. Every held reply is dropped, and so is any reply to a request
//!   that was sent before, because it may come from the old copy. Those clients retry with the same seq.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::{Notify, oneshot};

/// What becomes of a held reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// A ready snapshot covers it: send it.
    Release,
    /// Another copy may have taken over: the client gets no confirmation.
    Drop,
}

#[derive(Debug, Default)]
struct Inner {
    /// Goes up at each `recovered`.
    generation: u64,
    /// The highest snapshot number since the last `recovered`.
    newest: u64,
    next_id: u64,
    held: BTreeMap<u64, Held>,
}

#[derive(Debug)]
struct Held {
    number: Option<u64>,
    verdict: oneshot::Sender<Verdict>,
}

#[derive(Debug, Default)]
pub struct Holds {
    inner: Mutex<Inner>,
    /// Woken when a reply without a number arrives.
    arrived: Notify,
    /// Woken at each `recovered`.
    replaced: Notify,
}

/// How many replies are held, for the logs and the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    pub held: usize,
    /// Of those, how many no snapshot covers yet.
    pub without_number: usize,
}

impl Holds {
    pub fn new() -> Arc<Self> {
        Arc::default()
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Note this when a request is sent to the service, and give it to [`Holds::hold`] with the reply.
    pub fn generation(&self) -> u64 {
        self.inner().generation
    }

    /// Holds a reply to a request sent in `generation`. None when a recovery happened since: the reply may come from
    /// the old copy, so it is dropped.
    pub fn hold(self: &Arc<Self>, generation: u64) -> Option<Ticket> {
        let mut inner = self.inner();
        if inner.generation != generation {
            return None;
        }
        let id = inner.next_id;
        inner.next_id += 1;
        let (verdict, waiting) = oneshot::channel();
        inner.held.insert(id, Held { number: None, verdict });
        drop(inner);
        self.arrived.notify_waiters();
        Some(Ticket { holds: self.clone(), id, waiting })
    }

    /// Snapshot `number` is about to begin. It covers every reply held now.
    pub fn starting(&self, number: u64) {
        let mut inner = self.inner();
        // A call that comes late, after a newer snapshot began, says nothing about the replies held now.
        if number <= inner.newest {
            return;
        }
        inner.newest = number;
        for held in inner.held.values_mut().filter(|held| held.number.is_none()) {
            held.number = Some(number);
        }
    }

    /// Snapshot `number` is in shared storage. Answers how many replies it released.
    pub fn ready(&self, number: u64) -> usize {
        let mut inner = self.inner();
        let covered: Vec<u64> = inner
            .held
            .iter()
            .filter(|(_, held)| held.number.is_some_and(|given| given <= number))
            .map(|(id, _)| *id)
            .collect();
        for id in &covered {
            if let Some(held) = inner.held.remove(id) {
                let _ = held.verdict.send(Verdict::Release);
            }
        }
        covered.len()
    }

    /// Another copy may have taken over. Answers how many replies were dropped.
    pub fn recovered(&self) -> usize {
        let mut inner = self.inner();
        inner.generation += 1;
        inner.newest = 0;
        let held = std::mem::take(&mut inner.held);
        self.replaced.notify_waiters();
        let dropped = held.len();
        for (_, held) in held {
            let _ = held.verdict.send(Verdict::Drop);
        }
        dropped
    }

    /// Returns once a reply is held that no snapshot covers yet.
    pub async fn waiting(&self) {
        loop {
            let arrived = self.arrived.notified();
            tokio::pin!(arrived);
            // Listen before looking, so that a reply arriving in between is not missed.
            arrived.as_mut().enable();
            if self.count().without_number > 0 {
                return;
            }
            arrived.await;
        }
    }

    /// Returns once a recovery has happened since `generation`.
    pub async fn replaced(&self, generation: u64) {
        loop {
            let replaced = self.replaced.notified();
            tokio::pin!(replaced);
            replaced.as_mut().enable();
            if self.generation() != generation {
                return;
            }
            replaced.await;
        }
    }

    pub fn count(&self) -> Count {
        let inner = self.inner();
        let without_number = inner.held.values().filter(|held| held.number.is_none()).count();
        Count { held: inner.held.len(), without_number }
    }
}

/// One held reply. Dropping it, as when its client goes away, lets it go without a verdict.
#[derive(Debug)]
pub struct Ticket {
    holds: Arc<Holds>,
    id: u64,
    waiting: oneshot::Receiver<Verdict>,
}

impl Ticket {
    /// Waits for the verdict.
    pub async fn verdict(&mut self) -> Verdict {
        (&mut self.waiting).await.unwrap_or(Verdict::Drop)
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        self.holds.inner().held.remove(&self.id);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// The verdict if there is one by now.
    fn now(ticket: &mut Ticket) -> Option<Verdict> {
        ticket.waiting.try_recv().ok()
    }

    #[test]
    fn a_snapshot_releases_only_what_was_held_before_it_began() {
        let holds = Holds::new();
        let mut before = holds.hold(holds.generation()).unwrap();
        holds.starting(7);
        let mut during = holds.hold(holds.generation()).unwrap();
        assert_eq!(holds.ready(7), 1);
        assert_eq!(now(&mut before), Some(Verdict::Release));
        assert_eq!(now(&mut during), None, "it arrived after snapshot 7 began, so 7 doesn't cover it");

        holds.starting(8);
        assert_eq!(holds.ready(8), 1);
        assert_eq!(now(&mut during), Some(Verdict::Release));
    }

    #[test]
    fn nothing_is_released_without_a_number_or_by_an_older_snapshot() {
        let holds = Holds::new();
        let mut early = holds.hold(holds.generation()).unwrap();
        assert_eq!(holds.ready(100), 0, "no snapshot began after it was held");
        holds.starting(8);
        assert_eq!(holds.ready(7), 0, "snapshot 7 began before snapshot 8 gave it a number");
        assert_eq!(now(&mut early), None);
    }

    #[test]
    fn a_starting_that_comes_late_covers_nothing() {
        let holds = Holds::new();
        holds.starting(8);
        let mut during = holds.hold(holds.generation()).unwrap();
        holds.starting(7);
        assert_eq!(holds.ready(8), 0, "it arrived after snapshot 8 began");
        assert_eq!(now(&mut during), None);
    }

    #[test]
    fn a_later_snapshot_releases_what_a_failed_one_covered() {
        let holds = Holds::new();
        let mut first = holds.hold(holds.generation()).unwrap();
        holds.starting(7);
        // Snapshot 7 failed, so ready(7) never comes.
        let mut second = holds.hold(holds.generation()).unwrap();
        holds.starting(8);
        assert_eq!(holds.count(), Count { held: 2, without_number: 0 });
        assert_eq!(holds.ready(8), 2);
        assert_eq!((now(&mut first), now(&mut second)), (Some(Verdict::Release), Some(Verdict::Release)));
    }

    #[test]
    fn a_recovery_drops_every_held_reply_and_every_reply_still_coming() {
        let holds = Holds::new();
        let sent = holds.generation();
        let mut numbered = holds.hold(sent).unwrap();
        holds.starting(7);
        let mut fresh = holds.hold(sent).unwrap();
        assert_eq!(holds.recovered(), 2);
        assert_eq!((now(&mut numbered), now(&mut fresh)), (Some(Verdict::Drop), Some(Verdict::Drop)));
        assert!(holds.hold(sent).is_none(), "a reply to a request sent before the recovery may be from the old copy");
        assert!(holds.hold(holds.generation()).is_some());
        assert_eq!(holds.ready(7), 0, "nothing of before is left to release");
    }

    #[test]
    fn a_client_that_goes_away_leaves_nothing_behind() {
        let holds = Holds::new();
        let ticket = holds.hold(holds.generation()).unwrap();
        assert_eq!(holds.count().held, 1);
        drop(ticket);
        assert_eq!(holds.count(), Count::default());
    }

    #[tokio::test]
    async fn waiting_answers_only_for_a_reply_that_no_snapshot_covers() {
        let holds = Holds::new();
        let quick =
            |holds: Arc<Holds>| async move { tokio::time::timeout(Duration::from_millis(50), holds.waiting()).await };
        assert!(quick(holds.clone()).await.is_err(), "nothing is held");

        let _covered = holds.hold(holds.generation()).unwrap();
        holds.starting(7);
        assert!(quick(holds.clone()).await.is_err(), "snapshot 7 already covers the only reply");

        let waiter = tokio::spawn({
            let holds = holds.clone();
            async move { holds.waiting().await }
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        let _new = holds.hold(holds.generation()).unwrap();
        tokio::time::timeout(Duration::from_secs(1), waiter).await.expect("a new reply wakes it").unwrap();
    }
}
