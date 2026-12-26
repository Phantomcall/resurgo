//! Deciding that a worker is dead, without being fooled by our own blindness.

use std::collections::BTreeMap;
use std::time::Duration;

use jiff::Timestamp;
use tokio::time::Instant;

use crate::cluster::Worker;

/// Workers report every 10 seconds. After Lifeline or the control server was away, one that looks dead may only not
/// have reported to it yet, so wait for longer than that.
const SETTLE: Duration = Duration::from_secs(15);
/// Not having seen the workers for this long counts as having been away.
const AWAY: Duration = Duration::from_secs(2);

pub struct Detector {
    confirm_after: Duration,
    dead: BTreeMap<String, (Instant, Timestamp)>,
    settled_at: Instant,
    last_look: Instant,
    blind: bool,
}

impl Detector {
    pub fn new(now: Instant, confirm_after: Duration) -> Self {
        Self { confirm_after, dead: BTreeMap::new(), settled_at: now + SETTLE, last_look: now, blind: false }
    }

    /// Takes what virtax says now, and answers the workers that are surely dead, with when each was first suspected.
    pub fn look(&mut self, now: Instant, workers: &[Worker]) -> Vec<(String, Timestamp)> {
        if now - self.last_look > AWAY {
            self.start_over(now);
        }
        self.last_look = now;

        let blind = !workers.iter().any(|worker| worker.alive);
        if blind {
            if !self.blind {
                tracing::error!("ALERT: every worker looks dead. Lifeline cuts no power until one is alive again");
            }
            self.start_over(now);
        }
        self.blind = blind;

        for worker in workers {
            if worker.alive {
                if self.dead.remove(&worker.name).is_some() {
                    tracing::warn!(worker = worker.name, "false alarm: the worker is alive again");
                }
            } else if !blind && !self.dead.contains_key(&worker.name) {
                tracing::warn!(worker = worker.name, "suspected: virtax reports the worker as dead");
                self.dead.insert(worker.name.clone(), (now, Timestamp::now()));
            }
        }
        self.dead.retain(|name, _| workers.iter().any(|worker| worker.name == *name));

        if now < self.settled_at {
            return Vec::new();
        }
        let sure = self.dead.iter().filter(|(_, (since, _))| now - *since >= self.confirm_after);
        sure.map(|(name, (_, at))| (name.clone(), *at)).collect()
    }

    fn start_over(&mut self, now: Instant) {
        self.dead.clear();
        self.settled_at = now + SETTLE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Looks every half second from `from` to `to`, and answers when a worker was first called dead.
    fn first_sure(detector: &mut Detector, start: Instant, from: f64, to: f64, alive: [bool; 2]) -> Option<f64> {
        let workers: Vec<Worker> =
            (0..2).map(|n| Worker { name: format!("w{n}"), alive: alive[n], open: true, room: None }).collect();
        let mut at = from;
        while at <= to {
            if !detector.look(start + Duration::from_secs_f64(at), &workers).is_empty() {
                return Some(at);
            }
            at += 0.5;
        }
        None
    }

    fn detector() -> (Detector, Instant) {
        let start = Instant::now();
        (Detector::new(start, Duration::from_secs(2)), start)
    }

    #[test]
    fn a_worker_has_to_stay_dead() {
        let (mut detector, start) = detector();
        assert_eq!(first_sure(&mut detector, start, 0.0, 20.0, [true, true]), None);
        assert_eq!(first_sure(&mut detector, start, 20.5, 22.0, [false, true]), None);
        assert_eq!(first_sure(&mut detector, start, 22.5, 25.0, [true, true]), None);
        assert_eq!(first_sure(&mut detector, start, 25.5, 40.0, [false, true]), Some(27.5));
    }

    #[test]
    fn nobody_is_dead_when_everybody_looks_dead() {
        let (mut detector, start) = detector();
        assert_eq!(first_sure(&mut detector, start, 0.0, 20.0, [true, true]), None);
        assert_eq!(first_sure(&mut detector, start, 20.5, 90.0, [false, false]), None);
        // The first to come back does not condemn the other at once.
        assert_eq!(first_sure(&mut detector, start, 90.5, 104.5, [false, true]), None);
        assert!(first_sure(&mut detector, start, 105.0, 120.0, [false, true]).is_some());
    }

    #[test]
    fn a_control_server_restart_condemns_nobody() {
        let (mut detector, start) = detector();
        assert_eq!(first_sure(&mut detector, start, 0.0, 20.0, [true, true]), None);
        // Nothing seen for 30 seconds, then a worker that has not reported to the new control server yet.
        assert_eq!(first_sure(&mut detector, start, 50.0, 60.0, [false, true]), None);
        assert_eq!(first_sure(&mut detector, start, 60.5, 80.0, [true, true]), None);
    }
}
