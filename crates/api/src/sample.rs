//! Sample data, so the control room can be built and shown before the API reads Lifeline itself.
//!
//! The same 40 seconds repeat: 6 calm seconds, then worker-0 loses power. The times of Lifeline's steps are the real
//! ones from run `cut-085751` of 26 December (results/manual-2026-12-26-lifeline). Everything is worked out from the
//! clock alone, so the same moment always gives the same answer.

use jiff::Timestamp;

use crate::model::{Health, Machine, MachineState, Outcome, Power, Recovery, Snapshot, Status, Step, StepAt, Worker};

/// How long one round lasts.
pub const ROUND: i64 = 40_000;
/// When in each round worker-0 loses power.
pub const CUT: i64 = 6_000;
/// When each step began, in milliseconds after the power cut, as Lifeline saved them in run `cut-085751`.
pub const STEPS: [i64; 7] = [7_700, 10_200, 10_260, 10_300, 10_320, 11_270, 13_330];
/// When the stuck recovery gives up. Lifeline really tries for 30 seconds: this is shorter, to show it sooner.
pub const GIVES_UP: i64 = 14_000;
/// Lifeline takes a snapshot every 5 seconds, and it is ready a little later.
const EVERY: i64 = 5_000;
const READY_AFTER: i64 = 300;
/// How many recoveries of earlier rounds are listed.
const KEPT: i64 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Scene {
    /// worker-0 loses power, and Lifeline brings shop back on worker-1.
    Cut,
    /// worker-0 loses power, but its power-off can't be confirmed, so nothing is restored.
    Stuck,
    /// Nothing goes wrong.
    Calm,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub scene: Scene,
    /// When the first round began, in milliseconds since 1970.
    pub began: i64,
}

impl Sample {
    /// What the API knows at `now`, in milliseconds since 1970.
    pub fn at(&self, now: i64) -> Snapshot {
        let round = (now - self.began).div_euclid(ROUND);
        let cut = self.began + round * ROUND + CUT;
        let since = now - cut;
        let current = self.recovery(cut, since);
        let broken = self.scene != Scene::Calm && since >= 0;

        let shop = match (&current, self.scene) {
            // A dead server takes no more snapshots, even before anyone notices.
            (None, _) | (_, Scene::Calm) => {
                self.machine("shop", Some("worker-0"), MachineState::Protected, if broken { cut } else { now })
            }
            (Some(recovery), _) => {
                let reached = |at| recovery.steps.iter().any(|step| step.step >= at);
                // The old copy is gone from retiring on, and the new one is reached from rerouting on.
                let worker = if reached(Step::Rerouting) {
                    Some("worker-1")
                } else if reached(Step::Retiring) {
                    None
                } else {
                    Some("worker-0")
                };
                let state = match recovery.result {
                    Outcome::Running => MachineState::Recovering,
                    Outcome::Done => MachineState::Protected,
                    Outcome::Failed => MachineState::Failed,
                };
                let mut shop = self.machine("shop", worker, state, cut);
                // Lifeline protects the new copy once it is done, and takes its first snapshot at once.
                let done = cut + STEPS[6];
                if recovery.result == Outcome::Done && now >= done + READY_AFTER {
                    let newest = done + (now - done - READY_AFTER).div_euclid(EVERY) * EVERY;
                    shop.last_ready_point = Some(format!("pnt_{newest}"));
                    shop.last_ready_at = Some(ms(newest + READY_AFTER));
                }
                shop
            }
        };
        let mut ledger = self.machine("ledger", Some("worker-1"), MachineState::Protected, now);
        ledger.strict = true;
        let mut scratch = self.machine("scratch", Some("worker-0"), MachineState::Unprotected, now);
        scratch.last_ready_point = None;
        scratch.last_ready_at = None;

        let noticed = broken && since >= STEPS[0];
        let fenced = self.scene == Scene::Cut && since >= STEPS[2];
        let worker_0 = Worker {
            name: "worker-0".into(),
            health: if noticed { Health::Dead } else { Health::Alive },
            power: if fenced {
                Power::Off
            } else if noticed {
                Power::Unknown
            } else {
                Power::On
            },
            // It answers Resurgo's check once a second, and none after the power cut.
            last_heard_at: Some(ms(self.heard(if broken { cut } else { now }))),
        };
        let worker_1 = Worker {
            name: "worker-1".into(),
            health: Health::Alive,
            power: Power::On,
            last_heard_at: Some(ms(self.heard(now))),
        };

        let mut recoveries: Vec<Recovery> = current.into_iter().collect();
        for earlier in (round - KEPT..round).rev().filter(|earlier| *earlier >= 0) {
            let cut = self.began + earlier * ROUND + CUT;
            recoveries.extend(self.recovery(cut, ROUND - CUT));
        }
        Snapshot {
            status: Status { machines: vec![shop, ledger, scratch], workers: vec![worker_0, worker_1] },
            recoveries,
        }
    }

    /// The recovery of the round whose power cut was at `cut`, `since` milliseconds later. None before it begins.
    fn recovery(&self, cut: i64, since: i64) -> Option<Recovery> {
        let fails = self.scene == Scene::Stuck;
        let steps: Vec<StepAt> = Step::ALL
            .into_iter()
            .zip(STEPS)
            .take(if fails { 2 } else { 7 })
            .filter(|(_, after)| since >= *after)
            .map(|(step, after)| StepAt { step, at: ms(cut + after) })
            .collect();
        if self.scene == Scene::Calm || steps.is_empty() {
            return None;
        }
        let chose = steps.iter().any(|step| step.step >= Step::Choosing);
        let result = if fails && since >= GIVES_UP {
            Outcome::Failed
        } else if steps.last().is_some_and(|step| step.step == Step::Done) {
            Outcome::Done
        } else {
            Outcome::Running
        };
        Some(Recovery {
            id: format!("rec_{cut}"),
            machine: "shop".into(),
            from: Some("worker-0".into()),
            to: chose.then(|| "worker-1".into()),
            point: chose.then(|| format!("pnt_{}", self.newest_point(cut))),
            result,
            reason: (result == Outcome::Failed).then(|| {
                "cannot confirm that worker-0 is off, so nothing was restored: \
                 `scripts/power off worker-0` failed (exit status: 1)"
                    .into()
            }),
            may_retry: false,
            refused: false,
            called_off: false,
            restarted: false,
            heard: None,
            steps,
        })
    }

    /// A machine whose newest point is the last one ready by `until`.
    fn machine(&self, name: &str, worker: Option<&str>, state: MachineState, until: i64) -> Machine {
        let point = self.newest_point(until);
        Machine {
            name: name.into(),
            worker: worker.map(str::to_owned),
            state,
            last_ready_point: Some(format!("pnt_{point}")),
            last_ready_at: Some(ms(point + READY_AFTER)),
            strict: false,
            warning: None,
        }
    }

    /// When the newest snapshot that was ready by `until` was taken. Snapshots are taken every 5 seconds from `began`.
    fn newest_point(&self, until: i64) -> i64 {
        self.began + (until - READY_AFTER - self.began).div_euclid(EVERY) * EVERY
    }

    /// The last whole second, counted from `began`, at or before `until`.
    fn heard(&self, until: i64) -> i64 {
        self.began + (until - self.began).div_euclid(1_000) * 1_000
    }
}

fn ms(millisecond: i64) -> Timestamp {
    Timestamp::from_millisecond(millisecond).expect("sample times are always valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEGAN: i64 = 1_798_300_000_000;

    fn cut(seconds_after_cut: f64) -> Snapshot {
        Sample { scene: Scene::Cut, began: BEGAN }.at(BEGAN + CUT + (seconds_after_cut * 1000.0) as i64)
    }

    fn shop(snapshot: &Snapshot) -> &Machine {
        &snapshot.status.machines[0]
    }

    fn steps(recovery: &Recovery) -> Vec<&str> {
        recovery.steps.iter().map(|step| step.step.name()).collect()
    }

    #[test]
    fn before_the_cut_all_is_calm() {
        let calm = cut(-1.0);
        assert!(calm.recoveries.is_empty());
        assert_eq!(shop(&calm).state, MachineState::Protected);
        assert!(calm.status.workers.iter().all(|worker| worker.health == Health::Alive && worker.power == Power::On));
    }

    #[test]
    fn worker_0_goes_silent_at_the_cut_and_virtax_notices_later() {
        let silent = cut(5.0);
        let worker_0 = &silent.status.workers[0];
        assert_eq!(worker_0.health, Health::Alive, "virtax hasn't noticed yet");
        assert_eq!(worker_0.last_heard_at, Some(ms(BEGAN + CUT)), "but it has stopped answering");
        assert_eq!(silent.status.workers[1].last_heard_at, Some(ms(BEGAN + CUT + 5_000)));
        assert!(silent.recoveries.is_empty());
        assert_eq!(shop(&silent).last_ready_point, shop(&cut(0.0)).last_ready_point, "a dead server takes no snapshot");

        let noticed = cut(8.0);
        assert_eq!((noticed.status.workers[0].health, noticed.status.workers[0].power), (Health::Dead, Power::Unknown));
        assert_eq!(steps(&noticed.recoveries[0]), ["suspected"]);
        assert_eq!(shop(&noticed).state, MachineState::Recovering);
    }

    #[test]
    fn the_recovery_follows_lifelines_real_times() {
        let fenced = cut(10.27);
        assert_eq!(fenced.status.workers[0].power, Power::Off);
        let recovery = &fenced.recoveries[0];
        assert_eq!(steps(recovery), ["suspected", "fencing", "choosing"]);
        assert_eq!(recovery.to.as_deref(), Some("worker-1"));
        assert_eq!(recovery.point, shop(&fenced).last_ready_point, "it restores the newest point before the cut");

        let done = cut(13.4);
        let recovery = &done.recoveries[0];
        assert_eq!(recovery.result, Outcome::Done);
        assert_eq!(recovery.steps.len(), 7);
        let took = recovery.steps[6].at.duration_since(recovery.steps[0].at);
        assert_eq!(took.as_millis(), 13_330 - 7_700);
        assert_eq!((shop(&done).worker.as_deref(), shop(&done).state), (Some("worker-1"), MachineState::Protected));
        assert_eq!(shop(&cut(10.31)).worker, None, "between the old copy and the new one it is on no server");
        assert_eq!(shop(&cut(11.3)).worker.as_deref(), Some("worker-1"));

        let later = cut(20.0);
        assert_ne!(shop(&later).last_ready_point, recovery.point, "the new copy has snapshots of its own");
    }

    #[test]
    fn earlier_rounds_stay_listed_newest_first() {
        let sample = Sample { scene: Scene::Cut, began: BEGAN };
        let third = sample.at(BEGAN + 2 * ROUND + CUT + 9_000);
        let ids: Vec<_> = third.recoveries.iter().map(|recovery| recovery.id.as_str()).collect();
        let id = |round: i64| format!("rec_{}", BEGAN + round * ROUND + CUT);
        assert_eq!(ids, [id(2), id(1), id(0)]);
        assert_eq!(third.recoveries[0].result, Outcome::Running);
        assert!(third.recoveries[1..].iter().all(|recovery| recovery.result == Outcome::Done));
        assert_eq!(sample.at(BEGAN + 30 * ROUND).recoveries.len(), 20, "only the newest are kept");
    }

    #[test]
    fn a_stuck_power_off_fails_and_restores_nothing() {
        let sample = Sample { scene: Scene::Stuck, began: BEGAN };
        let trying = sample.at(BEGAN + CUT + 12_000);
        assert_eq!(steps(&trying.recoveries[0]), ["suspected", "fencing"]);
        assert_eq!(trying.status.workers[0].power, Power::Unknown);

        let failed = sample.at(BEGAN + CUT + GIVES_UP);
        let recovery = &failed.recoveries[0];
        assert_eq!(recovery.result, Outcome::Failed);
        assert!(recovery.reason.as_deref().unwrap().contains("cannot confirm that worker-0 is off"));
        assert_eq!((recovery.to.as_ref(), recovery.point.as_ref()), (None, None));
        assert_eq!((shop(&failed).worker.as_deref(), shop(&failed).state), (Some("worker-0"), MachineState::Failed));
    }

    #[test]
    fn calm_has_no_recovery_ever() {
        let sample = Sample { scene: Scene::Calm, began: BEGAN };
        for second in 0..90 {
            let snapshot = sample.at(BEGAN + second * 1_000);
            assert!(snapshot.recoveries.is_empty());
            assert!(snapshot.status.workers.iter().all(|worker| worker.health == Health::Alive));
        }
    }
}
