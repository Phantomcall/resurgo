//! Catching up: how strict mode loses nothing without making anybody wait for a snapshot.
//!
//! The proxy is not on the server that dies. So it remembers every write since the last few snapshots, and when a copy
//! takes over from a snapshot, it tells that copy all of it again, in the same order. The rules:
//!
//! 1. **Remembered first.** A write is noted before the service gets it, so whatever a client was told is in the log.
//! 2. **One at a time.** The next write goes out once the last one is answered. So there is only one order that the
//!    service can have seen, and it is the log's. Reads change nothing and go side by side. The exception is a write that
//!    takes longer than the service may take to answer: the next one goes out then, and may overtake it.
//! 3. **A snapshot falls between two writes.** While one is taken, no write is under way. So each write is either
//!    wholly in it or wholly after it, and none is ever carried out twice.
//! 4. **Nobody reaches the new copy before it has caught up.** Lifeline says so before it moves the public port.
//! 5. **Every answer is compared.** The new copy has to say what the old one said. If it does not, the service does not
//!    do the same thing twice, and Lifeline raises an alert.
//!
//! A client whose request was under way when the server died keeps its connection and gets the new copy's answer.
//!
//! One task owns the log and does all of this in turn, so there are no two of these steps at the same time.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use axum::response::Response;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::{Instant, sleep, sleep_until, timeout_at};

use crate::service::{Kept, Reply, Service, Silence, refuse, uncertain};

/// How many snapshots can be caught up from. If the newest does not start, Lifeline tries two older ones.
const KEEP: usize = 4;
/// For how long a snapshot may keep the writes waiting. It normally takes 0.2 s.
const LONGEST_PAUSE: Duration = Duration::from_secs(15);

#[derive(Clone, Debug)]
pub struct Limits {
    /// How long a client may wait. Longer than a recovery.
    pub patience: Duration,
    /// After this many writes, the next snapshot is due at once. The new copy needs a while to hear them all again.
    pub writes: u64,
    /// The most bytes of writes to remember since the last snapshot. Then writes wait for the next one.
    pub bytes: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { patience: Duration::from_secs(120), writes: 2_000, bytes: 256 << 20 }
    }
}

/// What a new copy heard again.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    pub writes: u64,
    /// How many of them it answered in another way than the old copy did.
    pub differed: u64,
}

/// Whether requests may go to the service, and to which copy of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Gate {
    open: bool,
    /// Goes up whenever another copy takes over.
    copy: u64,
}

type Done<T> = oneshot::Sender<T>;

enum Command {
    Write(Arc<Kept>, Done<Response>),
    Starting(u64, Done<bool>),
    Ready(u64),
    Failed(u64),
    Recovering(String, Done<()>),
    Recovered(String, Option<u64>, Done<Result<Heard, String>>),
    Covered(Done<Vec<u64>>),
}

/// Strict mode by catching up. Clones of it lead to the same log.
#[derive(Clone)]
pub struct CatchUp {
    service: Arc<Service>,
    limits: Limits,
    commands: mpsc::UnboundedSender<Command>,
    gate: watch::Receiver<Gate>,
    due: watch::Receiver<bool>,
}

const REPLACED: &str = "another copy has taken over since, or the proxy is stopping";

impl CatchUp {
    /// Needs a Tokio runtime.
    pub fn start(service: Arc<Service>, limits: Limits) -> Self {
        let (commands, received) = mpsc::unbounded_channel();
        let (gate, gate_seen) = watch::channel(Gate { open: false, copy: 0 });
        let (due, due_seen) = watch::channel(true);
        let log = Log {
            service: service.clone(),
            limits: limits.clone(),
            gate,
            due,
            entries: VecDeque::new(),
            first: 0,
            cursor: 0,
            marks: BTreeMap::new(),
            newest: 0,
            stage: Stage::NoSnapshot,
            pause: None,
            copy: None,
            replaced: BTreeSet::new(),
        };
        tokio::spawn(log.run(received));
        Self { service, limits, commands, gate: gate_seen, due: due_seen }
    }

    /// Carries a client's request out, and answers it.
    pub async fn answer(&self, request: Kept) -> Response {
        if request.only_reads() { self.read(request).await } else { self.write(request).await }
    }

    async fn write(&self, request: Kept) -> Response {
        let (reply, answered) = oneshot::channel();
        self.tell(Command::Write(Arc::new(request), reply));
        match tokio::time::timeout(self.limits.patience, answered).await {
            Ok(Ok(response)) => response,
            _ => refuse(
                StatusCode::SERVICE_UNAVAILABLE,
                "this took too long, and may have happened. Is Lifeline running? Retry with the same seq",
            ),
        }
    }

    async fn read(&self, request: Kept) -> Response {
        let end = Instant::now() + self.limits.patience;
        let mut gate = self.gate.clone();
        let mut last = Silence::NotSent;
        loop {
            let seen = match timeout_at(end, gate.wait_for(|gate| gate.open)).await {
                Ok(Ok(open)) => *open,
                _ => return uncertain(last),
            };
            let answer = tokio::select! {
                answer = self.service.ask(&request) => answer,
                // The old server may never answer.
                _ = gate.wait_for(|gate| gate.copy != seen.copy) => continue,
            };
            match answer {
                Ok(reply) => return reply.into(),
                // The machine is there, so it is only slow.
                Err(Silence::TooLate) if self.service.is_there().await => return uncertain(Silence::TooLate),
                Err(silence) => last = silence,
            }
            if Instant::now() >= end {
                return uncertain(last);
            }
            sleep(Duration::from_millis(50)).await;
        }
    }

    fn tell(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Returns once the next snapshot should not wait for its turn.
    pub async fn waiting(&self) {
        let _ = self.due.clone().wait_for(|due| *due).await;
    }

    /// Snapshot `number` is about to begin. Answers true once no write is under way. From then until [`Self::ready`] or
    /// [`Self::failed`], none goes out.
    pub async fn starting(&self, number: u64) -> bool {
        let (done, answer) = oneshot::channel();
        self.tell(Command::Starting(number, done));
        answer.await.unwrap_or(false)
    }

    /// Snapshot `number` is in shared storage.
    pub fn ready(&self, number: u64) {
        self.tell(Command::Ready(number));
    }

    /// There is no snapshot `number`.
    pub fn failed(&self, number: u64) {
        self.tell(Command::Failed(number));
    }

    /// The snapshots a new copy could catch up from.
    pub async fn covered(&self) -> Vec<u64> {
        let (done, answer) = oneshot::channel();
        self.tell(Command::Covered(done));
        answer.await.unwrap_or_default()
    }

    /// The machine with the id `copy` takes over. From now on nobody reaches the service until it has caught up.
    pub async fn recovering(&self, copy: &str) {
        let (done, answer) = oneshot::channel();
        self.tell(Command::Recovering(copy.to_owned(), done));
        let _ = answer.await;
    }

    /// The machine with the id `copy` runs from this snapshot, and the public port leads to it. Answers once it has
    /// caught up. Without a snapshot, someone went back to an old one on purpose, so the log is forgotten.
    pub async fn recovered(&self, copy: &str, snapshot: Option<u64>) -> Result<Heard, String> {
        let (done, answer) = oneshot::channel();
        self.tell(Command::Recovered(copy.to_owned(), snapshot, done));
        answer.await.unwrap_or_else(|_| Err(REPLACED.to_owned()))
    }
}

/// One write.
struct Entry {
    request: Arc<Kept>,
    state: State,
    /// What the service said, for the comparison.
    said: Option<u64>,
    /// The client, until it has its answer.
    client: Option<Done<Response>>,
    /// The bytes of all writes up to this one.
    total: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The service has not got it.
    New,
    /// The service got it, or may have.
    Sent,
    /// Its client had gone away before the service got it, so it is never sent.
    Dropped,
}

#[derive(Debug)]
struct Mark {
    /// The position of the first write that is not in the snapshot.
    at: u64,
    is_ready: bool,
}

/// A snapshot that keeps the writes waiting.
struct Pause {
    number: u64,
    /// Until the last write is answered.
    done: Option<Done<bool>>,
    ends: Instant,
}

enum Stage {
    /// No ready snapshot is known yet. If the server died now, a write would be lost, so none goes out.
    NoSnapshot,
    Running,
    /// Another copy is about to take over.
    Closed,
    /// A copy hears everything again up to the position `until`.
    CatchingUp {
        until: u64,
        heard: Heard,
        done: Vec<Done<Result<Heard, String>>>,
    },
}

struct Log {
    service: Arc<Service>,
    limits: Limits,
    gate: watch::Sender<Gate>,
    due: watch::Sender<bool>,
    entries: VecDeque<Entry>,
    /// The position of the first entry. Positions count all writes since the proxy started.
    first: u64,
    /// The position of the write that is under way, or goes out next.
    cursor: u64,
    /// By the snapshot's number.
    marks: BTreeMap<u64, Mark>,
    newest: u64,
    stage: Stage,
    pause: Option<Pause>,
    /// The last copy that took over, and what it heard once it has caught up.
    copy: Option<(String, Option<Heard>)>,
    /// The copies before that one. A call for one of them comes too late, and must not take the service back.
    replaced: BTreeSet<String>,
}

type UnderWay = Pin<Box<dyn Future<Output = Result<Reply, Silence>> + Send>>;

impl Log {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        let mut under_way: Option<UnderWay> = None;
        loop {
            if under_way.is_none() {
                self.mark();
                under_way = self.next().map(|request| {
                    let service = self.service.clone();
                    Box::pin(async move { service.insist(&request).await }) as UnderWay
                });
            }
            self.due.send_if_modified(|due| std::mem::replace(due, self.is_due()) != *due);
            let pause_ends = self.pause.as_ref().map(|pause| pause.ends);
            tokio::select! {
                biased;
                command = commands.recv() => {
                    let Some(command) = command else { return };
                    if self.take(command) {
                        // It went to the old copy, or would go to the wrong one.
                        under_way = None;
                    }
                }
                answer = async { under_way.as_mut().expect("it is there").await }, if under_way.is_some() => {
                    under_way = None;
                    self.answered(answer);
                }
                () = sleep_until(pause_ends.unwrap_or_else(Instant::now)), if pause_ends.is_some() => self.end_pause(),
            }
        }
    }

    fn next_position(&self) -> u64 {
        self.first + self.entries.len() as u64
    }

    fn entry(&mut self, position: u64) -> &mut Entry {
        &mut self.entries[(position - self.first) as usize]
    }

    /// Where the newest snapshot falls that is ready, or could be.
    fn last_mark(&self) -> u64 {
        self.marks.last_key_value().map_or(self.first, |(_, mark)| mark.at)
    }

    /// The bytes of the writes from the position `from` up to `to`, which is not counted.
    fn bytes(&self, from: u64, to: u64) -> usize {
        let before = |position: u64| match position.checked_sub(self.first + 1) {
            Some(index) => self.entries[index as usize].total,
            None => self.entries.front().map_or(0, |first| first.total - first.request.bytes()),
        };
        before(to) - before(from)
    }

    /// How much was written since the newest snapshot that is ready.
    fn unsafe_bytes(&self) -> usize {
        let ready = self.marks.values().rev().find(|mark| mark.is_ready).map_or(self.first, |mark| mark.at);
        self.bytes(ready, self.cursor)
    }

    fn is_due(&self) -> bool {
        if self.pause.is_some() {
            return false;
        }
        match self.stage {
            Stage::NoSnapshot => true,
            Stage::Running => {
                self.cursor.saturating_sub(self.last_mark()) >= self.limits.writes
                    || self.unsafe_bytes() * 2 >= self.limits.bytes
            }
            _ => false,
        }
    }

    /// The write to send now. None while there is none, or none may go out.
    fn next(&mut self) -> Option<Arc<Kept>> {
        match self.stage {
            Stage::CatchingUp { .. } => {}
            Stage::Running if self.pause.is_none() && self.unsafe_bytes() < self.limits.bytes => {}
            _ => return None,
        }
        while self.cursor < self.next_position() {
            let entry = self.entry(self.cursor);
            if entry.state == State::New && entry.client.as_ref().is_none_or(Done::is_closed) {
                entry.state = State::Dropped;
            }
            if entry.state != State::Dropped {
                entry.state = State::Sent;
                return Some(entry.request.clone());
            }
            self.cursor += 1;
            self.has_caught_up();
        }
        None
    }

    fn answered(&mut self, answer: Result<Reply, Silence>) {
        let entry = self.entry(self.cursor);
        let said = answer.as_ref().ok().map(|reply| {
            let mut hasher = DefaultHasher::new();
            (reply.status.as_u16(), &reply.body[..]).hash(&mut hasher);
            hasher.finish()
        });
        let differs = entry.said.is_some() && entry.said != said;
        let request = entry.request.clone();
        // The first answer is the one that counts: a client may have it.
        entry.said = entry.said.or(said);
        if let Some(client) = entry.client.take() {
            let _ = client.send(answer.map_or_else(uncertain, Response::from));
        }
        if let Stage::CatchingUp { heard, .. } = &mut self.stage {
            heard.writes += 1;
            if differs {
                heard.differed += 1;
                if heard.differed <= 3 {
                    tracing::warn!(method = %request.method, path = request.path, "the new copy gave another answer");
                }
            }
        }
        self.cursor += 1;
        self.has_caught_up();
    }

    fn has_caught_up(&mut self) {
        let Stage::CatchingUp { until, heard, done } = &mut self.stage else { return };
        if self.cursor < *until {
            return;
        }
        let heard = *heard;
        for done in std::mem::take(done) {
            let _ = done.send(Ok(heard));
        }
        tracing::info!(writes = heard.writes, differed = heard.differed, "the new copy has caught up");
        if let Some((_, result)) = &mut self.copy {
            *result = Some(heard);
        }
        self.run_freely();
    }

    fn run_freely(&mut self) {
        self.stage = Stage::Running;
        self.gate.send_modify(|gate| gate.open = true);
    }

    /// If a snapshot waits for the last write to be answered, it falls here.
    fn mark(&mut self) {
        let Some(pause) = &mut self.pause else { return };
        let Some(done) = pause.done.take() else { return };
        let number = pause.number;
        self.marks.insert(number, Mark { at: self.cursor, is_ready: false });
        if done.send(true).is_err() {
            // Lifeline did not wait for the answer, so it does not say when that snapshot is ready either.
            self.marks.remove(&number);
            self.pause = None;
        }
    }

    /// The snapshot takes too long, or Lifeline is gone. It may still be taken, with later writes in it.
    fn end_pause(&mut self) {
        let Some(pause) = self.pause.take() else { return };
        tracing::warn!(snapshot = pause.number, "it keeps the writes waiting for too long, so it does not count");
        self.marks.remove(&pause.number);
    }

    fn end_pause_of(&mut self, number: u64) {
        if self.pause.as_ref().is_some_and(|pause| pause.number == number) {
            self.pause = None;
        }
    }

    /// Carries a call out. Answers whether the write under way has to be given up.
    fn take(&mut self, command: Command) -> bool {
        match command {
            Command::Write(request, client) => {
                let total = self.entries.back().map_or(0, |last| last.total) + request.bytes();
                self.entries.push_back(Entry { request, state: State::New, said: None, client: Some(client), total });
            }
            Command::Starting(number, done) => {
                let may = matches!(self.stage, Stage::NoSnapshot | Stage::Running) && number > self.newest;
                if !may {
                    let _ = done.send(false);
                    return false;
                }
                self.newest = number;
                if let Some(given_up) = self.pause.take() {
                    self.marks.remove(&given_up.number);
                }
                self.pause = Some(Pause { number, done: Some(done), ends: Instant::now() + LONGEST_PAUSE });
            }
            Command::Ready(number) => {
                self.end_pause_of(number);
                if let Some(mark) = self.marks.get_mut(&number) {
                    mark.is_ready = true;
                    if matches!(self.stage, Stage::NoSnapshot) {
                        self.run_freely();
                    }
                    // A copy that catches up may still need what comes before this snapshot.
                    if matches!(self.stage, Stage::Running) {
                        self.forget();
                    }
                }
            }
            Command::Failed(number) => {
                self.end_pause_of(number);
                self.marks.remove(&number);
            }
            Command::Covered(done) => {
                let _ = done.send(self.marks.keys().copied().collect());
            }
            Command::Recovering(copy, done) => {
                let is_known = self.copy.as_ref().is_some_and(|(known, _)| *known == copy);
                let is_new = !is_known && !self.replaced.contains(&copy);
                if is_new {
                    self.close(copy);
                }
                let _ = done.send(());
                return is_new;
            }
            Command::Recovered(copy, snapshot, done) => return self.catch_up(copy, snapshot, done),
        }
        false
    }

    /// From now on nobody reaches the service.
    fn close(&mut self, copy: String) {
        self.gate.send_modify(|gate| *gate = Gate { open: false, copy: gate.copy + 1 });
        self.service.renew();
        self.pause = None;
        self.replaced.extend(self.copy.take().map(|(last, _)| last));
        self.copy = Some((copy, None));
        // Whoever still waits for the copy before this one hears that it was replaced.
        self.stage = Stage::Closed;
    }

    fn catch_up(&mut self, copy: String, snapshot: Option<u64>, done: Done<Result<Heard, String>>) -> bool {
        if self.replaced.contains(&copy) {
            let _ = done.send(Err(format!("another copy has taken over since {copy} did")));
            return false;
        }
        if let Some((known, Some(heard))) = &self.copy
            && *known == copy
        {
            let _ = done.send(Ok(*heard));
            return false;
        }
        let is_known = self.copy.as_ref().is_some_and(|(known, _)| *known == copy);
        if is_known && let Stage::CatchingUp { done: waiting, .. } = &mut self.stage {
            waiting.push(done);
            return false;
        }
        if !is_known {
            self.close(copy);
        }
        let Some(number) = snapshot else {
            self.start_over();
            let _ = done.send(Ok(Heard::default()));
            return true;
        };
        let Some(at) = self.marks.get(&number).map(|mark| mark.at) else {
            let _ = done.send(Err(format!("what was written after snapshot {number} is not known here")));
            return true;
        };
        self.service.renew();
        self.cursor = at;
        let new = self.entries.iter().position(|entry| entry.state == State::New);
        let until = new.map_or(self.next_position(), |new| self.first + new as u64).max(at);
        tracing::info!(snapshot = number, writes = until - at, "a new copy hears again what came after its snapshot");
        self.stage = Stage::CatchingUp { until, heard: Heard::default(), done: vec![done] };
        self.has_caught_up();
        true
    }

    /// Someone went back to an old snapshot on purpose. What happened since is forgotten, but whoever still waits gets
    /// an answer.
    fn start_over(&mut self) {
        self.first = self.next_position();
        let mut total = 0;
        for entry in std::mem::take(&mut self.entries).into_iter().filter(|entry| entry.client.is_some()) {
            total += entry.request.bytes();
            self.entries.push_back(Entry { state: State::New, total, ..entry });
        }
        self.cursor = self.first;
        self.marks.clear();
        self.stage = Stage::NoSnapshot;
        if let Some((_, result)) = &mut self.copy {
            *result = Some(Heard::default());
        }
    }

    /// Drops what no snapshot that may still be used needs.
    fn forget(&mut self) {
        let ready: Vec<u64> = self.marks.iter().filter(|(_, mark)| mark.is_ready).map(|(number, _)| *number).collect();
        let mut keep = ready.len().saturating_sub(KEEP);
        // Many large writes: rather fewer snapshots than too much memory.
        let bytes = |number: &u64| self.bytes(self.marks[number].at, self.next_position());
        while keep + 1 < ready.len() && bytes(&ready[keep]) > self.limits.bytes {
            keep += 1;
        }
        let Some(oldest) = ready.get(keep).copied() else { return };
        self.marks = self.marks.split_off(&oldest);
        let at = self.marks[&oldest].at;
        self.entries.drain(..(at - self.first) as usize);
        self.first = at;
    }
}
