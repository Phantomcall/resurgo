//! The writes, saved on disk before anyone is told they are saved.
//!
//! They live in one file, one JSON line per write, and only ever grow at the end. A single thread writes that file. It
//! takes every write that is waiting, appends them together and syncs once, so a sync is shared by many writes. Only
//! after the sync are the writes visible in the log and their callers answered.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::{Arc, RwLock};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};

/// The most writes that share one sync.
const BATCH: usize = 1024;
/// Writes waiting for the writer thread. Callers wait when it is full.
const QUEUE: usize = 4096;
const FILE: &str = "writes.jsonl";
const LOCK: &str = "lock";

/// One write, as it is saved and as `GET /log` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub index: u64,
    pub client: String,
    pub seq: u64,
    pub value: String,
}

/// The disk failed, so the service takes no more writes. A write it was busy with may or may not be on disk.
#[derive(Debug)]
pub struct Broken;

#[derive(Default)]
struct Memory {
    entries: Vec<Entry>,
    /// The index of each client's request number, so that a repeat gets the index of the first.
    seen: HashMap<(String, u64), u64>,
}

struct Pending {
    client: String,
    seq: u64,
    value: String,
    answer: oneshot::Sender<Result<u64, Broken>>,
}

pub struct Store {
    memory: Arc<RwLock<Memory>>,
    queue: mpsc::Sender<Pending>,
    /// Held while the store is open and its writer runs, so that a second copy of the service cannot use the folder.
    _lock: Arc<File>,
}

impl Store {
    /// Reads what is saved in `dir`, and starts the thread that writes there. Refuses a folder that another copy of
    /// the service is using.
    pub fn open(dir: &Path) -> Result<Self> {
        fs::create_dir_all(dir).with_context(|| format!("cannot make {}", dir.display()))?;
        let lock_path = dir.join(LOCK);
        let lock = File::create(&lock_path).with_context(|| format!("cannot open {}", lock_path.display()))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                bail!(
                    "another copy of the service is using {}. Stop it, or give this one another --data",
                    dir.display()
                )
            }
            Err(TryLockError::Error(error)) => {
                return Err(error).with_context(|| format!("cannot lock {}", lock_path.display()));
            }
        }
        let path = dir.join(FILE);
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&path)
            .with_context(|| format!("cannot open {}", path.display()))?;
        let memory = load(&mut file).with_context(|| format!("cannot read {}", path.display()))?;
        tracing::info!(writes = memory.entries.len(), file = %path.display(), "read the saved writes");
        let memory = Arc::new(RwLock::new(memory));
        let (queue, waiting) = mpsc::channel(QUEUE);
        let shared = memory.clone();
        let lock = Arc::new(lock);
        let held = lock.clone();
        std::thread::Builder::new()
            .name("kv-demo-writer".into())
            .spawn(move || {
                write_all(file, &shared, waiting);
                drop(held);
            })
            .context("cannot start the thread that writes to disk")?;
        Ok(Self { memory, queue, _lock: lock })
    }

    /// Saves a write and answers its index once it is on disk. A repeat of a client's request number changes nothing
    /// and answers the index of the first.
    pub async fn write(&self, client: String, seq: u64, value: String) -> Result<u64, Broken> {
        let (answer, answered) = oneshot::channel();
        self.queue.send(Pending { client, seq, value, answer }).await.map_err(|_| Broken)?;
        answered.await.map_err(|_| Broken)?
    }

    /// The saved writes from index `from` on, at most `limit` of them.
    pub fn log(&self, from: u64, limit: Option<usize>) -> Vec<Entry> {
        let memory = self.memory.read().unwrap_or_else(|poisoned| poisoned.into_inner());
        let from = usize::try_from(from).unwrap_or(usize::MAX).min(memory.entries.len());
        let rest = &memory.entries[from..];
        rest[..limit.unwrap_or(rest.len()).min(rest.len())].to_vec()
    }

    /// True once the disk failed.
    pub fn is_broken(&self) -> bool {
        self.queue.is_closed()
    }
}

/// Reads the saved writes. A last line without its newline, as a crash during a write leaves it, is removed: nobody
/// was told that write was saved. Anything else that is wrong stops the service, a damaged last line included,
/// because a guess could lose a confirmed write.
fn load(file: &mut File) -> Result<Memory> {
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    let mut memory = Memory::default();
    let mut good = 0;
    while good < bytes.len() {
        let rest = &bytes[good..];
        let Some(end) = rest.iter().position(|byte| *byte == b'\n') else { break };
        let entry: Entry = match serde_json::from_slice(&rest[..end]) {
            Ok(entry) => entry,
            // A whole line was written in one go and synced, so even the last one was confirmed. Never drop it.
            Err(error) => {
                bail!("line {} is damaged ({error}). Move the file away to start empty", memory.entries.len() + 1)
            }
        };
        let line = memory.entries.len() + 1;
        ensure!(entry.index == memory.entries.len() as u64, "line {line} has index {}, not {}", entry.index, line - 1);
        let key = (entry.client.clone(), entry.seq);
        if let Some(first) = memory.seen.insert(key, entry.index) {
            bail!("line {line} repeats client {} and seq {}, first saved at index {first}", entry.client, entry.seq);
        }
        memory.entries.push(entry);
        good += end + 1;
    }
    if good < bytes.len() {
        tracing::warn!(bytes = bytes.len() - good, "removed a write that was cut off by a crash");
        file.set_len(good as u64)?;
        file.sync_all()?;
    }
    Ok(memory)
}

/// The writer thread. It stops when the disk fails, and then every write is refused.
fn write_all(mut file: File, memory: &RwLock<Memory>, mut waiting: mpsc::Receiver<Pending>) {
    let mut buffer = Vec::new();
    while let Some(first) = waiting.blocking_recv() {
        let mut batch = vec![first];
        while batch.len() < BATCH {
            match waiting.try_recv() {
                Ok(next) => batch.push(next),
                Err(_) => break,
            }
        }
        let (new, answers) = number(&memory.read().unwrap_or_else(|poisoned| poisoned.into_inner()), batch);
        buffer.clear();
        for entry in &new {
            serde_json::to_writer(&mut buffer, entry).expect("an entry is always valid JSON");
            buffer.push(b'\n');
        }
        let saved = if new.is_empty() { Ok(()) } else { file.write_all(&buffer).and_then(|()| file.sync_data()) };
        if let Err(error) = saved {
            tracing::error!(%error, "cannot save writes. No more writes are taken: restart the service");
            for (answer, _) in answers {
                let _ = answer.send(Err(Broken));
            }
            return;
        }
        let mut memory = memory.write().unwrap_or_else(|poisoned| poisoned.into_inner());
        for entry in new {
            memory.seen.insert((entry.client.clone(), entry.seq), entry.index);
            memory.entries.push(entry);
        }
        drop(memory);
        for (answer, index) in answers {
            let _ = answer.send(Ok(index));
        }
    }
}

/// Gives each write in a batch its index: the next free one, or the one its first copy got.
#[allow(clippy::type_complexity)]
fn number(memory: &Memory, batch: Vec<Pending>) -> (Vec<Entry>, Vec<(oneshot::Sender<Result<u64, Broken>>, u64)>) {
    let mut next = memory.entries.len() as u64;
    let mut here: HashMap<(String, u64), u64> = HashMap::new();
    let mut new = Vec::new();
    let mut answers = Vec::with_capacity(batch.len());
    for Pending { client, seq, value, answer } in batch {
        let key = (client, seq);
        let index = match memory.seen.get(&key).or_else(|| here.get(&key)) {
            Some(&index) => index,
            None => {
                let index = next;
                next += 1;
                new.push(Entry { index, client: key.0.clone(), seq, value });
                here.insert(key, index);
                index
            }
        };
        answers.push((answer, index));
    }
    (new, answers)
}
