//! The part of virtax that a run uses, with answers in the format of the real one.

use std::fs;
use std::time::Duration;

use resurgo_quorum::time::now_ns;
use serde_json::{Value, json};

use crate::cluster::{Flaw, Now, Thing};
use crate::demo::Demo;

pub const STARTED_AT: &str = "2026-12-28T15:00:05.1Z";
/// What the real one says for a machine that is still stopping.
const PHASE: &str = "error: the machine cannot do this in the phase it is in\n  phase: running\n  toward: stopped";

/// A machine of another person, with all that belongs to it. No run may touch it.
pub fn somebody_elses() -> Vec<Thing> {
    let thing = |kind, json| Thing { kind, json };
    vec![
        thing("machine", json!({ "id": "mch_shop", "name": "shop", "labels": {}, "on": "worker-1" })),
        thing("disk", json!({ "id": "dsk_shop", "name": "boot-shop", "labels": {} })),
        // Most disks of snapshots have no name.
        thing("disk", json!({ "id": "dsk_frozen", "labels": { "resurgo/recovery": "rec_1" }, "frozen": true })),
        thing(
            "point",
            json!({ "id": "pnt_shop", "name": "resurgo", "labels": { "resurgo/machine": "shop" }, "ready": true }),
        ),
        thing("port", json!({ "id": "prt_shop", "name": "shop", "labels": {} })),
        thing("network", json!({ "id": "net_shop", "name": "shop", "labels": {} })),
    ]
}

pub fn answer(now: &mut Now, words: &[&str]) -> Result<String, String> {
    let after = |flag: &str| words.iter().position(|word| *word == flag).map(|at| words[at + 1]);
    let name = after("--name").unwrap_or_default();
    match words {
        ["node", "list", ..] => Ok(nodes(now).to_string()),
        ["cluster", "pool", ..] => {
            let volume = json!({ "volume": "storage-1", "size": 100_u64 << 30, "used": now.used, "handed": 0 });
            Ok(json!({ "reserve": 5_u64 << 30, "volumes": [volume] }).to_string())
        }
        ["range", "list", ..] => {
            let range = |name: &str, usage: &str| json!({ "name": name, "use": usage });
            Ok(json!({ "ranges": [range("inside", "machines"), range("ports", "ports")] }).to_string())
        }
        // Just after a worker died, the real one can be too slow to answer.
        ["point", "list", "--label", ..] if now.says_nothing() => Err("error: no answer in time".into()),
        [kind, "list", ..] => {
            let (key, value) = after("--label").and_then(|label| label.split_once('=')).unzip();
            let wanted = |thing: &&Thing| {
                thing.kind == *kind && key.is_none_or(|key| thing.json["labels"][key] == value.unwrap())
            };
            let found: Vec<_> = now.things.iter().filter(wanted).map(|thing| &thing.json).collect();
            let kinds = format!("{kind}s");
            // One good answer about our snapshots is enough to begin the run, but it is the only one.
            let last = *kind == "point" && key.is_some() && !found.is_empty() && now.cut_ns == 0;
            let answer = json!({ kinds: found }).to_string();
            if *kind == "point" && key.is_some() {
                now.told = now.count;
            }
            now.silent |= last && now.flaw.is_silent_early();
            Ok(answer)
        }
        ["disk", "wait", ..] => Ok("ready".into()),
        ["network", "create", ..] => Ok(add(now, "network", json!({ "id": "net_1", "name": name }))),
        ["disk", "from-image", ..] => Ok(add(now, "disk", json!({ "id": "dsk_boot", "name": name, "ready": false }))),
        ["machine", "create", disk, ..] => {
            let protect = after("--label") == Some("resurgo/protect=true");
            assert!(protect && after("--on") == Some("worker-0") && *disk == "dsk_boot", "{words:?}");
            let files = now.files.join("first");
            fs::create_dir(&files).unwrap();
            let demo = Demo::start(&files, "127.0.0.1:0", STARTED_AT);
            now.address = Some(demo.address.clone());
            now.service = Some((demo, "worker-0".into(), files));
            Ok(add(now, "machine", machine("mch_old", name, "worker-0", disk)))
        }
        ["port", "allocate", "ports", "tcp", "--to", "mch_old:eth0:8080", ..] => {
            let port: u16 = now.address.as_ref().unwrap().rsplit(':').next().unwrap().parse().unwrap();
            Ok(add(now, "port", json!({ "id": "prt_1", "name": name, "address": "127.0.0.1", "port": port })))
        }
        ["machine", "stop", id, "--force"] => {
            let machine = now.things.iter_mut().find(|thing| thing.json["id"] == *id).ok_or("no such machine")?;
            machine.json["stopping"] = true.into();
            Ok(String::new())
        }
        ["machine", "remove", id, "--disks", "all"] => remove_machine(now, id),
        // The real one's errors have a second line, too.
        ["point", "remove", id] if now.flaw == Flaw::SnapshotsStay => {
            Err(format!("error: the storage does not answer\n  point: {id}"))
        }
        ["port", "release", id] | ["point" | "disk" | "network", "remove", id] => {
            let used =
                |thing: &Thing| thing.json["disk"] == *id || (*id == "net_1" && thing.json["name"] == name_of(now, id));
            if now.things.iter().any(|thing| thing.kind == "machine" && used(thing)) {
                return Err(format!("error: a machine still uses {id}"));
            }
            remove(now, id)
        }
        _ => Err(format!("error: the pretend vx doesn't know: {}", words.join(" "))),
    }
}

pub fn machine(id: &str, name: &str, on: &str, disk: &str) -> Value {
    let devices = json!([
        { "kind": "block", "name": "boot", "disk": disk },
        { "kind": "net", "name": "eth0", "network": "net_1", "address": "10.128.0.3" }
    ]);
    json!({ "id": id, "name": name, "on": on, "disk": disk, "shape": { "devices": devices } })
}

pub fn add(now: &mut Now, kind: &'static str, mut json: Value) -> String {
    if json["labels"].is_null() {
        json["labels"] = json!({});
    }
    let text = json.to_string();
    now.things.push(Thing { kind, json });
    text
}

pub fn remove(now: &mut Now, id: &str) -> Result<String, String> {
    let at = now.things.iter().position(|thing| thing.json["id"] == *id);
    now.things.remove(at.ok_or_else(|| format!("error: there is no {id}"))?);
    Ok(String::new())
}

fn name_of(now: &Now, id: &str) -> Value {
    now.things.iter().find(|thing| thing.json["id"] == *id).map(|thing| thing.json["name"].clone()).unwrap_or_default()
}

/// The first try fails, because the machine is still stopping. So it does on the real one.
fn remove_machine(now: &mut Now, id: &str) -> Result<String, String> {
    let machine = now.things.iter_mut().find(|thing| thing.json["id"] == *id).ok_or("no such machine")?;
    let on = machine.json["on"].as_str().unwrap().to_owned();
    if machine.json["stopping"] != true || machine.json["tried"].is_null() {
        machine.json["tried"] = true.into();
        return Err(PHASE.into());
    }
    if now.on[&on].is_none() {
        return Err(format!("error: {on} does not answer"));
    }
    let disk = machine.json["disk"].as_str().unwrap().to_owned();
    now.kill_on(&on);
    remove(now, id)?;
    remove(now, &disk)
}

/// A worker is healthy a moment after it was turned on.
pub const STARTING: Duration = Duration::from_millis(500);

fn nodes(now: &mut Now) -> Value {
    let since = now.on[&now.cut];
    if now.cut_ns > 0 && now.healthy_ns == 0 && since.is_some_and(|since| since.elapsed() > STARTING) {
        now.healthy_ns = now_ns();
    }
    let worker = |name: &str| {
        let heard = now.flaw != Flaw::WorkerSeemsDead || name != "worker-1";
        let alive = heard && now.is_healthy(name);
        json!({ "kind": "worker", "name": name, "health": if alive { "alive" } else { "dead" } })
    };
    json!({ "members": [{ "kind": "control", "name": "ctl-0" }, worker("worker-0"), worker("worker-1")] })
}
