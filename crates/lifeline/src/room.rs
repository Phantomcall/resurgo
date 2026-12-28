//! Whether the other workers have room for a worker's machines, asked before that worker dies.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::Instant;

use crate::cluster::{Machine, Worker};
use crate::status::Problem;

/// The protected machines that could not come back if their worker died now, by id. A recovery picks the healthy worker
/// with the most room for each machine, and so does this. All the machines of one worker have to fit at the same time.
pub fn lacking<'a>(workers: &[Worker], protected: &[&'a Machine]) -> BTreeMap<&'a str, Problem> {
    let mut lacking = BTreeMap::new();
    for from in workers.iter().filter(|worker| worker.alive) {
        let mut others: Vec<_> = workers
            .iter()
            .filter(|worker| worker.alive && worker.open && worker.name != from.name)
            .map(|worker| (worker.room.unwrap_or(0), &worker.name))
            .collect();
        let mut machines: Vec<_> =
            protected.iter().filter(|machine| machine.worker.as_ref() == Some(&from.name)).collect();
        machines.sort_by_key(|machine| std::cmp::Reverse(machine.memory));
        for machine in machines {
            let needs = machine.memory;
            let problem = match others.iter_mut().max_by_key(|(room, _)| *room) {
                Some((room, _)) if *room >= needs => {
                    *room -= needs;
                    continue;
                }
                Some((room, other)) => Problem {
                    reason: format!(
                        "it needs {} MiB, and no other worker would have more than {} MiB left, on {other}",
                        mib(needs),
                        mib(*room)
                    ),
                    advice: "move or remove machines on another worker, or add a worker".to_owned(),
                },
                None => Problem {
                    reason: "no other worker is healthy and takes machines".to_owned(),
                    advice: "bring another worker back, or add one".to_owned(),
                },
            };
            lacking.insert(machine.id.as_str(), problem);
        }
    }
    lacking
}

fn mib(bytes: u64) -> u64 {
    bytes >> 20
}

/// A worker that reports late looks dead for a moment, and that is no lack of room.
const LASTS: Duration = Duration::from_secs(5);

/// Says each lack of room once, and once more when it is over.
#[derive(Default)]
pub struct Watch(BTreeMap<String, (Instant, bool)>);

impl Watch {
    /// Takes what is lacking now, and answers the ids of the machines to say something about: those that have lacked
    /// room for a while, and those that were said to and no longer do.
    pub fn look(&mut self, now: Instant, lacking: &BTreeMap<&str, Problem>) -> Vec<String> {
        let mut changed = Vec::new();
        self.0.retain(|id, (_, said)| {
            let lacks = lacking.contains_key(id.as_str());
            if *said && !lacks {
                changed.push(id.clone());
            }
            lacks
        });
        for id in lacking.keys() {
            let (since, said) = self.0.entry((*id).to_owned()).or_insert((now, false));
            if !*said && now - *since >= LASTS {
                *said = true;
                changed.push((*id).to_owned());
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lack_of_room_is_said_once_and_not_when_it_is_short() {
        let (start, mut watch) = (Instant::now(), Watch::default());
        let problem = Problem { reason: String::new(), advice: String::new() };
        let (none, lack) = (BTreeMap::new(), BTreeMap::from([("mch_1", problem)]));
        let mut look = |at: u64, lacking| watch.look(start + Duration::from_secs(at), lacking).len();
        // It lacks room for 3 seconds, then for a minute, then again.
        let seen: Vec<_> = (0..90)
            .filter(|&at| look(at, if at < 3 || (10..70).contains(&at) || at >= 80 { &lack } else { &none }) > 0)
            .collect();
        assert_eq!(seen, [15, 70, 85]);
    }
}
