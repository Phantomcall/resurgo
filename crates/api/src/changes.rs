//! Events, worked out by comparing what the API knew before with what it knows now. That way sample data and live
//! data give the same events, and an event never says something that `GET /v1/status` doesn't show.

use std::collections::HashMap;

use jiff::Timestamp;

use crate::model::{Event, Health, Kind, Outcome, Power, Snapshot};

/// What changed from `before` to `after`, as events dated `at`.
pub fn changes(before: &Snapshot, after: &Snapshot, at: Timestamp) -> Vec<Event> {
    let event = |kind, machine: Option<&str>, worker: Option<&str>, recovery: Option<&str>, detail: String| Event {
        at,
        kind,
        machine: machine.map(str::to_owned),
        worker: worker.map(str::to_owned),
        recovery: recovery.map(str::to_owned),
        detail: Some(detail),
    };
    let mut events = Vec::new();

    let workers: HashMap<_, _> = before.status.workers.iter().map(|worker| (worker.name.as_str(), worker)).collect();
    for worker in &after.status.workers {
        let was = workers.get(worker.name.as_str());
        if was.is_none_or(|was| was.health != worker.health || was.power != worker.power) {
            let health = match worker.health {
                Health::Alive => "alive",
                Health::Dead => "dead",
            };
            let power = match worker.power {
                Power::On => "on",
                Power::Off => "off",
                Power::Unknown => "unknown",
            };
            events.push(event(Kind::WorkerHealth, None, Some(&worker.name), None, format!("{health}, power {power}")));
        }
    }

    let machines: HashMap<_, _> =
        before.status.machines.iter().map(|machine| (machine.name.as_str(), machine)).collect();
    for machine in &after.status.machines {
        let was = machines.get(machine.name.as_str()).and_then(|was| was.last_ready_point.as_deref());
        if let Some(point) = machine.last_ready_point.as_deref().filter(|point| Some(*point) != was) {
            let (name, worker) = (Some(machine.name.as_str()), machine.worker.as_deref());
            events.push(event(Kind::SnapshotReady, name, worker, None, point.to_owned()));
        }
    }

    let recoveries: HashMap<_, _> = before.recoveries.iter().map(|recovery| (recovery.id.as_str(), recovery)).collect();
    // Oldest first, so that the events come in the order things happened.
    for recovery in after.recoveries.iter().rev() {
        let was = recoveries.get(recovery.id.as_str());
        let told = was.map_or(0, |was| was.steps.len());
        let (machine, worker, id) =
            (Some(recovery.machine.as_str()), recovery.from.as_deref(), Some(recovery.id.as_str()));
        for step in recovery.steps.iter().skip(told) {
            events.push(event(Kind::RecoveryStep, machine, worker, id, step.step.name().to_owned()));
        }
        let failed_now = recovery.result == Outcome::Failed && was.is_none_or(|was| was.result != Outcome::Failed);
        if failed_now {
            let why =
                recovery.reason.clone().unwrap_or_else(|| "the recovery failed, and Lifeline gave no reason".into());
            events.push(event(Kind::Alert, machine, worker, id, why));
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Machine, MachineState, Recovery, Status, Step, StepAt, Worker};

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_second(1_798_300_000 + seconds).unwrap()
    }

    fn worker(health: Health, power: Power) -> Worker {
        Worker { name: "worker-0".into(), health, power, last_heard_at: Some(at(0)) }
    }

    fn machine(point: Option<&str>) -> Machine {
        Machine {
            name: "shop".into(),
            worker: Some("worker-0".into()),
            state: MachineState::Protected,
            last_ready_point: point.map(str::to_owned),
            last_ready_at: point.map(|_| at(0)),
            strict: false,
            warning: None,
        }
    }

    fn recovery(steps: &[Step], result: Outcome) -> Recovery {
        Recovery {
            id: "rec_1".into(),
            machine: "shop".into(),
            from: Some("worker-0".into()),
            to: None,
            point: None,
            result,
            reason: (result == Outcome::Failed).then(|| "cannot confirm that worker-0 is off".into()),
            may_retry: false,
            refused: false,
            called_off: false,
            restarted: false,
            heard: None,
            steps: steps.iter().map(|&step| StepAt { step, at: at(1) }).collect(),
        }
    }

    fn snapshot(worker: Worker, machine: Machine, recoveries: Vec<Recovery>) -> Snapshot {
        Snapshot { status: Status { machines: vec![machine], workers: vec![worker] }, recoveries }
    }

    fn told(events: &[Event]) -> Vec<(Kind, Option<&str>)> {
        events.iter().map(|event| (event.kind, event.detail.as_deref())).collect()
    }

    #[test]
    fn nothing_changed_means_no_event() {
        let one = snapshot(worker(Health::Alive, Power::On), machine(Some("pnt_1")), vec![]);
        assert!(changes(&one, &one.clone(), at(2)).is_empty());
    }

    #[test]
    fn a_new_point_a_dead_worker_and_each_new_step_are_told_in_order() {
        let before = snapshot(worker(Health::Alive, Power::On), machine(Some("pnt_1")), vec![]);
        let after = snapshot(
            worker(Health::Dead, Power::Unknown),
            machine(Some("pnt_2")),
            vec![recovery(&[Step::Suspected, Step::Fencing], Outcome::Running)],
        );
        let events = changes(&before, &after, at(2));
        assert_eq!(
            told(&events),
            [
                (Kind::WorkerHealth, Some("dead, power unknown")),
                (Kind::SnapshotReady, Some("pnt_2")),
                (Kind::RecoveryStep, Some("suspected")),
                (Kind::RecoveryStep, Some("fencing")),
            ]
        );
        assert!(events.iter().all(|event| event.at == at(2)));
        assert_eq!(events[2].recovery.as_deref(), Some("rec_1"));
        assert_eq!(events[2].worker.as_deref(), Some("worker-0"));
    }

    #[test]
    fn a_failed_recovery_is_an_alert_once() {
        let running = recovery(&[Step::Suspected, Step::Fencing], Outcome::Running);
        let failed = recovery(&[Step::Suspected, Step::Fencing], Outcome::Failed);
        let base = |recoveries| snapshot(worker(Health::Dead, Power::Unknown), machine(Some("pnt_1")), recoveries);
        let events = changes(&base(vec![running]), &base(vec![failed.clone()]), at(3));
        assert_eq!(told(&events), [(Kind::Alert, Some("cannot confirm that worker-0 is off"))]);
        assert!(changes(&base(vec![failed.clone()]), &base(vec![failed]), at(4)).is_empty());
    }

    #[test]
    fn a_point_that_disappears_is_no_event() {
        let before = snapshot(worker(Health::Alive, Power::On), machine(Some("pnt_1")), vec![]);
        let after = snapshot(worker(Health::Alive, Power::On), machine(None), vec![]);
        assert!(changes(&before, &after, at(2)).is_empty());
    }
}
