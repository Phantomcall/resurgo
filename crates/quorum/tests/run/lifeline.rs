//! What Lifeline does, in short: snapshots all the time, and a recovery when the worker dies.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread::sleep;
use std::time::Duration;

use jiff::Timestamp;
use resurgo_lifeline::config::Config;
use resurgo_lifeline::proxy::{Call, Http, Proxy};
use resurgo_quorum::run::cost::snapshots::{READY, TOOK};
use resurgo_quorum::time::now_ns;
use resurgo_quorum::watch::suspicion::{DROPPED, RAISED};
use serde_json::{Value, json};
use tokio::runtime::Runtime;

use crate::cluster::{Flaw, Now, RUN};
use crate::demo::{Demo, copy_files};
use crate::virtax::{self, STARTED_AT};

/// What the real one saved on 28 December. The report reads it, so it has to be complete.
const REAL: &str =
    include_str!("../../../../results/manual-2026-12-28-storage/power-cuts-005257/recoveries/rec_1798419222093.json");
const FAILED: &str = "rec_1798469999000";
const ID: &str = "rec_1798470000000";
/// The new copy.
const NEW: &str = "mch_new";

/// Works until the process with this number ends, as the real one would.
pub fn start(now: Arc<Mutex<Now>>, process: &str, settings: &Path) {
    let process = Path::new("/proc").join(process);
    // The real one's own code reads the settings.
    let config = Config::read(settings).unwrap();
    let recoveries = config.state_dir.join("recoveries");
    let power_off = config.power["worker-0"].off.clone();
    let mut strict = config.strict.then(|| Strict::new(&config.proxy));
    let log = settings.with_file_name("lifeline.log");
    std::thread::spawn(move || {
        let write = |line: String| {
            let mut log = fs::OpenOptions::new().append(true).open(&log).unwrap();
            writeln!(log, "{}  {line}", Timestamp::now()).unwrap();
        };
        let say = |what: &str| write(format!("WARN resurgo_lifeline::detect: {what} worker=\"worker-0\""));
        let say_ready = |id: &str| {
            write(format!("INFO resurgo_lifeline::snapshots: {READY} machine=\"{RUN}\" point=\"{id}\"{TOOK}7"));
        };
        let flaw = now.lock().unwrap().flaw;
        strict.iter().for_each(|strict| strict.tell(Call::Recovered));
        // One that was killed goes on where it was.
        if let Ok(record) = fs::read_to_string(recoveries.join(format!("{ID}.json"))) {
            let mut recovery = Recovery { recoveries: &recoveries, record: serde_json::from_str(&record).unwrap() };
            recovery.go_on(&now, strict.as_ref(), &process, || {});
        }
        while process.exists() {
            let may_take = strict.as_mut().is_none_or(Strict::starting);
            let (taken, dead, confirm) = {
                let mut now = now.lock().unwrap();
                let taken = (may_take && now.answers() && !now.frozen)
                    .then(|| snapshot(&mut now, strict.as_ref().map(|strict| strict.number)));
                let dead = !now.is_alive("worker-0") && now.flaw != Flaw::LifelineSleeps && !recoveries.exists();
                (taken, dead, now.confirm)
            };
            if dead {
                say(RAISED);
            }
            if strict.is_none() && flaw != Flaw::SnapshotsAreNeverReady {
                taken.iter().for_each(|id| say_ready(id));
            }
            // Before it acts, it has to be sure that the worker is dead. In strict mode, a snapshot takes a part of this
            // time, and the clients only write in the rest of it.
            if let Some(strict) = &strict {
                sleep(Duration::from_millis(200));
                match taken {
                    Some(id) if finish(&mut now.lock().unwrap(), &id) => {
                        strict.tell(Call::Ready(strict.number));
                        say_ready(&id);
                    }
                    _ => strict.tell(Call::Failed(strict.number)),
                }
                sleep(Duration::from_millis(600));
            }
            sleep(Duration::from_millis(400));
            if dead && flaw == Flaw::LifelineCrashes {
                Command::new("kill").args(["-9", process.file_name().unwrap().to_str().unwrap()]).status().unwrap();
                return;
            }
            if dead {
                sleep(confirm);
            }
            if dead && process.exists() {
                // It never starts a copy before that. The worker can be cut off from the network, and run on.
                if flaw != Flaw::LifelineLeavesThePowerOn && now.lock().unwrap().is_alive("worker-0") {
                    // A false alarm. The real one doesn't even make a record then.
                    say(DROPPED);
                    continue;
                }
                let cut = || {
                    let off = Command::new("sh").args(["-c", &power_off]).status().unwrap();
                    assert!(off.success(), "{power_off}");
                };
                if !matches!(flaw, Flaw::LifelineLeavesThePowerOn | Flaw::LifelineCutsThePowerLate) {
                    cut();
                }
                recover(&now, &recoveries, strict.as_ref(), &process, || {
                    if flaw == Flaw::LifelineCutsThePowerLate {
                        sleep(Duration::from_millis(500));
                        cut();
                    }
                });
            }
        }
    });
}

/// What it tells the strict proxy, with the real one's own code.
struct Strict {
    proxy: Http,
    runtime: Runtime,
    number: u64,
}

impl Strict {
    /// Its numbers go up from the time, like the real one's. So one that starts again does not give a number twice.
    fn new(address: &str) -> Self {
        let number = now_ns() / 1_000_000;
        Self { proxy: Http::new(address).unwrap(), runtime: Runtime::new().unwrap(), number }
    }

    /// If the proxy does not do it, clients get no answers. Then the test fails.
    fn tell(&self, call: Call) {
        let _ = self.runtime.block_on(self.proxy.send(call));
    }

    /// Whether the proxy is ready for the next snapshot. It can't be while a write is under way to a server that is dead,
    /// and the real one does not wait for that either.
    fn starting(&mut self) -> bool {
        self.number += 1;
        let answer = self.proxy.send(Call::Starting(self.number));
        let answer = self.runtime.block_on(async { tokio::time::timeout(Duration::from_millis(300), answer).await });
        matches!(answer, Ok(Ok(_)))
    }
}

/// Takes one, and removes all but the newest three. The real one needs a moment until it is `ready`. That only matters in
/// strict mode, where it has a number.
fn snapshot(now: &mut Now, number: Option<u64>) -> String {
    now.count += 1;
    let (id, made) = (format!("pnt_{}", now.count), Timestamp::now().to_string());
    copy_files(&now.service.as_ref().unwrap().2, &now.files.join(&id));
    let mut labels = json!({ "resurgo/machine": RUN });
    if let Some(number) = number {
        labels["resurgo/snapshot"] = number.to_string().into();
    }
    let ready = number.is_none() && now.flaw != Flaw::SnapshotsAreNeverReady;
    virtax::add(now, "point", json!({ "id": id, "name": "resurgo", "labels": labels, "made": made, "ready": ready }));
    remove_old(now);
    id
}

fn remove_old(now: &mut Now) {
    let kept = if now.flaw == Flaw::VirtaxIsSilentEarly && now.cut_ns > 0 { usize::MAX } else { 3 };
    for old in points(now).iter().rev().skip(kept) {
        virtax::remove(now, old).unwrap();
    }
}

/// Makes it ready, unless its worker has died since it began. Then it never will be.
fn finish(now: &mut Now, id: &str) -> bool {
    let answers = now.answers() && !now.frozen;
    let point = now.things.iter_mut().find(|thing| thing.json["id"] == *id);
    let (Some(point), true) = (point, answers) else { return false };
    point.json["ready"] = true.into();
    remove_old(now);
    true
}

/// The ids of our machine's snapshots that are ready, the newest last.
fn points(now: &Now) -> Vec<String> {
    let ours = now.things.iter().filter(|thing| {
        thing.kind == "point" && thing.json["labels"]["resurgo/machine"] == RUN && thing.json["ready"] != false
    });
    ours.map(|thing| thing.json["id"].as_str().unwrap().to_owned()).collect()
}

/// The number that the strict proxy knows this snapshot by.
fn number_of(now: &Now, point: &str) -> Option<u64> {
    let point = now.things.iter().find(|thing| thing.json["id"] == *point)?;
    point.json["labels"]["resurgo/snapshot"].as_str()?.parse().ok()
}

/// `taken_over` is what it does when the new copy runs. `false` if it was killed before it was done.
fn recover(
    now: &Mutex<Now>,
    recoveries: &Path,
    strict: Option<&Strict>,
    process: &Path,
    taken_over: impl FnOnce(),
) -> bool {
    let points = {
        let mut now = now.lock().unwrap();
        // The newest one is needed now, and it can be too new to be noted already. The real one takes much longer.
        now.silent &= strict.is_none();
        points(&now)
    };
    // The first try is with the newest one, and the second with the oldest one. So something is always lost. In strict
    // mode, that may not happen, so it is the newest one again.
    let [oldest, _, newest] = &points[..] else { panic!("too few snapshots: {points:?}") };
    let point = if strict.is_some() { newest } else { oldest };
    fs::create_dir_all(recoveries).unwrap();
    let mut recovery = Recovery { recoveries, record: serde_json::from_str(REAL).unwrap() };
    for (key, value) in [("id", ID), ("machine", RUN), ("point", point), ("result", "running")] {
        recovery.record[key] = value.into();
    }
    recovery.record["steps"] = json!([]);
    for step in ["suspected", "fencing", "choosing", "retiring"] {
        recovery.enter(step);
    }
    // The first try fails. Lifeline starts another one by itself, so nobody may give up yet.
    let mut failed = Recovery { recoveries, record: recovery.record.clone() };
    for (key, value) in [("id", FAILED), ("point", newest), ("result", "failed")] {
        failed.record[key] = value.into();
    }
    failed.enter("restoring");
    failed.save();
    sleep(Duration::from_millis(300));
    recovery.enter("restoring");
    recovery.save();
    recovery.go_on(now, strict, process, taken_over)
}

/// Lifeline's record, which is saved before each step.
struct Recovery<'a> {
    recoveries: &'a Path,
    record: Value,
}

impl Recovery<'_> {
    fn enter(&mut self, step: &str) {
        let step = json!({ "step": step, "at": Timestamp::now().to_string() });
        self.record["steps"].as_array_mut().unwrap().push(step);
    }

    fn is_in(&self, step: &str) -> bool {
        self.record["steps"].as_array().unwrap().last().unwrap()["step"] == step
    }

    fn save(&self) {
        let id = self.record["id"].as_str().unwrap();
        let part = self.recoveries.join(format!("{id}.part"));
        fs::write(&part, self.record.to_string()).unwrap();
        fs::rename(part, self.recoveries.join(format!("{id}.json"))).unwrap();
    }

    /// Goes on from the step that was saved last. `false` if it was killed before it was done.
    fn go_on(&mut self, now: &Mutex<Now>, strict: Option<&Strict>, process: &Path, taken_over: impl FnOnce()) -> bool {
        let point = self.record["point"].as_str().unwrap().to_owned();
        if self.is_in("restoring") {
            sleep(Duration::from_millis(400));
            // Any worker will do. If both are off, it waits.
            let worker = loop {
                if !process.exists() {
                    return false;
                }
                let on = |worker: &&str| now.lock().unwrap().is_healthy(worker);
                match ["worker-1", "worker-0"].into_iter().find(on) {
                    Some(worker) => break worker,
                    None => sleep(Duration::from_millis(20)),
                }
            };
            strict.iter().for_each(|strict| strict.tell(Call::Recovering(NEW.into())));
            start_copy(&mut now.lock().unwrap(), &point, worker);
            taken_over();
            self.enter("rerouting");
            self.record["to"] = worker.into();
            self.save();
        }
        if self.is_in("rerouting") {
            if let Some(strict) = strict {
                let number = number_of(&now.lock().unwrap(), &point);
                strict.tell(Call::CaughtUp(NEW.into(), number));
            }
            sleep(Duration::from_millis(400));
            if !process.exists() {
                return false;
            }
            self.enter("done");
            self.record["result"] = "done".into();
            self.save();
            sleep(Duration::from_millis(300));
            let mut now = now.lock().unwrap();
            now.silent = false;
            if strict.is_none() && now.flaw != Flaw::VirtaxIsSilentEarly {
                // It is old, so Lifeline removes it as soon as nobody needs it. Then nobody can ask about it any more. In
                // strict mode it is the newest one, and goes when there are three newer ones.
                virtax::remove(&mut now, &point).unwrap();
            }
        }
        true
    }
}

fn start_copy(now: &mut Now, point: &str, worker: &str) {
    // The old machine goes, but its disk stays. So it is with the real one.
    virtax::remove(now, "mch_old").unwrap();
    let files = now.files.join("second");
    copy_files(&now.files.join(point), &files);
    let started_at = if now.flaw == Flaw::MemoryIsLost { "2026-12-28T15:00:31.7Z" } else { STARTED_AT };
    // Two can't have one address on this computer.
    now.kill_on("worker-0");
    let demo = Demo::start(&files, now.address.as_ref().unwrap(), started_at);
    now.service = Some((demo, worker.into(), files));
    now.taken_over_ns = now_ns();
    // One copy is left from the try that failed, and one is for the machine.
    for (disk, recovery) in [("dsk_tried", FAILED), ("dsk_copy", ID)] {
        let labels = json!({ "resurgo/recovery": recovery, "resurgo/copy-of": "dsk_frozen" });
        virtax::add(now, "disk", json!({ "id": disk, "name": recovery, "labels": labels }));
    }
    virtax::add(now, "machine", virtax::machine(NEW, RUN, worker, "dsk_copy"));
}
