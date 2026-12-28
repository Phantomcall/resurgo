//! What Lifeline does, in short: snapshots all the time, and a recovery when the worker dies.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use jiff::Timestamp;
use resurgo_lifeline::config::Config;
use serde_json::{Value, json};

use crate::cluster::{Flaw, Now, RUN};
use crate::demo::{Demo, copy_files};
use crate::virtax::{self, STARTED_AT};

/// What the real one saved on 28 December. The report reads it, so it has to be complete.
const REAL: &str =
    include_str!("../../../../results/manual-2026-12-28-storage/power-cuts-005257/recoveries/rec_1798419222093.json");
const FAILED: &str = "rec_1798469999000";
const ID: &str = "rec_1798470000000";

/// Works until the process with this number ends, as the real one would.
pub fn start(now: Arc<Mutex<Now>>, process: &str, settings: &Path) {
    let process = Path::new("/proc").join(process);
    // The real one's own code reads the settings.
    let recoveries = Config::read(settings).unwrap().state_dir.join("recoveries");
    std::thread::spawn(move || {
        let flaw = now.lock().unwrap().flaw;
        while process.exists() {
            let dead = {
                let mut now = now.lock().unwrap();
                if now.service.is_some() {
                    snapshot(&mut now);
                }
                !now.is_on("worker-0") && now.flaw != Flaw::LifelineSleeps && !recoveries.exists()
            };
            // Before it acts, it has to be sure that the worker is dead.
            sleep(Duration::from_millis(400));
            if dead && flaw == Flaw::LifelineCrashes {
                Command::new("kill").args(["-9", process.file_name().unwrap().to_str().unwrap()]).status().unwrap();
                return;
            }
            if dead && process.exists() {
                recover(&now, &recoveries);
            }
        }
    });
}

/// Takes one, and removes all but the newest three.
fn snapshot(now: &mut Now) {
    now.count += 1;
    let (id, made) = (format!("pnt_{}", now.count), Timestamp::now().to_string());
    copy_files(&now.service.as_ref().unwrap().2, &now.files.join(&id));
    let labels = json!({ "resurgo/machine": RUN });
    let ready = now.flaw != Flaw::SnapshotsAreNeverReady;
    virtax::add(now, "point", json!({ "id": id, "name": "resurgo", "labels": labels, "made": made, "ready": ready }));
    let kept = if now.flaw == Flaw::VirtaxIsSilentEarly && now.cut_ns > 0 { usize::MAX } else { 3 };
    let points = points(now);
    for old in points.iter().rev().skip(kept) {
        virtax::remove(now, old).unwrap();
    }
}

/// The ids of our machine's snapshots, the newest last.
fn points(now: &Now) -> Vec<String> {
    let ours =
        now.things.iter().filter(|thing| thing.kind == "point" && thing.json["labels"]["resurgo/machine"] == RUN);
    ours.map(|thing| thing.json["id"].as_str().unwrap().to_owned()).collect()
}

fn recover(now: &Mutex<Now>, recoveries: &Path) {
    // The first try is with the newest one, and the second with the oldest one. So something is always lost.
    let points = points(&now.lock().unwrap());
    let [point, _, newest] = &points[..] else { panic!("too few snapshots: {points:?}") };
    fs::create_dir_all(recoveries).unwrap();
    let mut record: Value = serde_json::from_str(REAL).unwrap();
    for (key, value) in [("id", ID), ("machine", RUN), ("point", point), ("result", "running")] {
        record[key] = value.into();
    }
    for step in record["steps"].as_array_mut().unwrap() {
        step["at"] = Timestamp::now().to_string().into();
    }
    let save = |record: &Value| {
        let id = record["id"].as_str().unwrap();
        let part = recoveries.join(format!("{id}.part"));
        fs::write(&part, record.to_string()).unwrap();
        fs::rename(part, recoveries.join(format!("{id}.json"))).unwrap();
    };
    // The first try fails. Lifeline starts another one by itself, so nobody may give up yet.
    let mut failed = record.clone();
    (failed["id"], failed["point"], failed["result"]) = (FAILED.into(), newest.as_str().into(), "failed".into());
    save(&failed);
    sleep(Duration::from_millis(300));
    save(&record);
    sleep(Duration::from_millis(200));
    {
        let mut now = now.lock().unwrap();
        // The old machine goes, but its disk stays. So it is with the real one.
        virtax::remove(&mut now, "mch_old").unwrap();
        let files = now.files.join("second");
        copy_files(&now.files.join(point), &files);
        let started_at = if now.flaw == Flaw::MemoryIsLost { "2026-12-28T15:00:31.7Z" } else { STARTED_AT };
        let demo = Demo::start(&files, now.address.as_ref().unwrap(), started_at);
        now.service = Some((demo, "worker-1".into(), files));
        // One copy is left from the try that failed, and one is for the machine.
        for (disk, recovery) in [("dsk_tried", FAILED), ("dsk_copy", ID)] {
            let labels = json!({ "resurgo/recovery": recovery, "resurgo/copy-of": "dsk_frozen" });
            virtax::add(&mut now, "disk", json!({ "id": disk, "name": recovery, "labels": labels }));
        }
        virtax::add(&mut now, "machine", virtax::machine("mch_new", RUN, "worker-1", "dsk_copy"));
    }
    record["result"] = "done".into();
    record["steps"].as_array_mut().unwrap().last_mut().unwrap()["at"] = Timestamp::now().to_string().into();
    save(&record);
    sleep(Duration::from_millis(300));
    let mut now = now.lock().unwrap();
    now.silent = false;
    if now.flaw != Flaw::VirtaxIsSilentEarly {
        // It is old, so Lifeline removes it as soon as nobody needs it. Then nobody can ask about it any more.
        virtax::remove(&mut now, point).unwrap();
    }
}
