//! Saves a made-up run the way that Quorum will save a real one.

use std::io::Write;
use std::path::Path;

use resurgo_quorum::evidence::Evidence;
use resurgo_quorum::history::{self, Call, Totals};
use resurgo_quorum::keep::{Clock, Counted, Folder, Moments, Snapshot};
use resurgo_quorum::run::plan::{Fault, Load, Plan};
use serde_json::json;
use tempfile::TempDir;

pub const RUN: &str = "r-20261228-005332";

/// What Lifeline saved about a real recovery on 28 December, in a power cut at about 00:53:32.
const RECOVERY: &str =
    include_str!("../../../../results/manual-2026-12-28-storage/power-cuts-005257/recoveries/rec_1798419222093.json");

/// The made-up runs begin in 1970, 20 seconds before their fault. This moves the fault to that power cut.
const LATER_NS: u64 = 1_798_419_212_300_000_000 - 20_000_000_000;

pub struct Saved {
    /// Stands in for the repository's folder. It is removed at the end of the test.
    pub root: TempDir,
    pub folder: Folder,
    /// What was saved.
    pub evidence: Evidence,
}

pub fn plan(strict: bool) -> Plan {
    Plan {
        run: RUN.into(),
        fault: Fault::Power,
        strict,
        seed: 7,
        commit: "b1bea7b".into(),
        worker: "worker-0".into(),
        fault_after_ms: 12_000,
        load: Load { clients: 2, timeout_ms: 10_000, pause_ms: 1_000, value_bytes: 32 },
        second: None,
        replay_of: None,
    }
}

pub fn save(run: Evidence) -> Saved {
    let evidence = move_to_december(run);
    let root = tempfile::tempdir().unwrap();
    let folder = Folder::create(root.path(), RUN).unwrap();
    let clock = Clock { ahead_ns: 2_500_000, within_ns: 3_000_000 };
    let moments = Moments {
        fault_ns: Some(evidence.fault_ns),
        power_off_ns: evidence.power_off_ns,
        still_on_ns: evidence.still_on_ns,
        second_ns: None,
        returned: evidence.returned,
        snapshot: evidence.snapshot_ns.map(|began| Snapshot { point: "pnt_1".into(), made_ns: began + 5_500_000 }),
        clock: Some(clock),
        counted: Some(Counted {
            clients: count(&evidence.calls),
            direct: count(&evidence.direct),
            probes: evidence.probes.len() as u64,
        }),
    };
    folder.write_json(Folder::PLAN, &plan(evidence.strict)).unwrap();
    folder.write_json(Folder::MOMENTS, &moments).unwrap();
    lines(&folder, Folder::HISTORY, evidence.calls.iter().map(|call| history::line(call, RUN)));
    lines(&folder, Folder::DIRECT, evidence.direct.iter().map(|call| history::line(call, RUN)));
    lines(&folder, Folder::PROBE, evidence.probes.iter().map(|probe| serde_json::to_string(probe).unwrap()));
    if let Some(stored) = &evidence.stored {
        let write = |write: &resurgo_quorum::stored::Stored| {
            let name = format!("{}-{}-", write.client, write.seq);
            let value = if write.intact { format!("{name:x<32}") } else { "garbled".into() };
            json!({ "index": write.index, "client": write.client, "seq": write.seq, "value": value })
        };
        let log: Vec<_> = stored.iter().map(write).collect();
        folder.write(Folder::STORED, &serde_json::to_string(&log).unwrap()).unwrap();
    }
    if evidence.power_off_ns.is_some() {
        folder.write(Folder::RECOVERY, RECOVERY).unwrap();
    }
    Saved { root, folder, evidence }
}

/// What the report makes of the run.
pub fn report(root: &Path) -> Result<resurgo_report::Run, Vec<String>> {
    let freeze = resurgo_report::CODE_FREEZE.parse().unwrap();
    let problems = |found: Vec<resurgo_report::Problem>| found.iter().map(ToString::to_string).collect();
    resurgo_report::one(root, RUN, freeze).map_err(problems)
}

fn lines(folder: &Folder, file: &str, lines: impl Iterator<Item = String>) {
    let mut out = folder.lines(file).unwrap();
    lines.for_each(|line| writeln!(out, "{line}").unwrap());
}

fn count(calls: &[Call]) -> Totals {
    let mut totals = Totals::default();
    calls.iter().for_each(|call| totals.add(call.answer));
    totals
}

fn move_to_december(mut run: Evidence) -> Evidence {
    let mut later = |time: &mut u64| *time += LATER_NS;
    later(&mut run.fault_ns);
    run.power_off_ns.as_mut().map(&mut later);
    run.still_on_ns.as_mut().map(&mut later);
    run.restoring_ns.as_mut().map(&mut later);
    run.snapshot_ns.as_mut().map(&mut later);
    if let Some(returned) = &mut run.returned {
        later(&mut returned.back_ns);
    }
    for call in run.calls.iter_mut().chain(&mut run.direct) {
        later(&mut call.start_ns);
        later(&mut call.end_ns);
    }
    for probe in &mut run.probes {
        later(&mut probe.start_ns);
        later(&mut probe.end_ns);
    }
    run
}
