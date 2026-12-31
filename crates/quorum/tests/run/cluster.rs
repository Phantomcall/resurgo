//! The pretend cluster: what is on, what virtax has, and where the service runs. The programs in `bin/` ask it.

use std::collections::BTreeMap;
use std::fs;
use std::net::SocketAddr;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::{Path as Named, State};
use axum::http::StatusCode;
use axum::routing::post;
use resurgo_quorum::judge::Judgement;
use resurgo_quorum::keep::Folder;
use resurgo_quorum::lab::{Host, Lab, Link, Pause, Power, Servers, Vx};
use resurgo_quorum::run::Quorum;
use resurgo_quorum::run::cost::Measured;
use resurgo_quorum::run::cost::measurement::{Case, Measurement};
use resurgo_quorum::run::cost::series::One;
use resurgo_quorum::run::ended::Ended;
use resurgo_quorum::run::limits::Limits;
use resurgo_quorum::run::plan::{Fault, Load, Plan};
use resurgo_quorum::time::now_ns;
use resurgo_quorum::watch::ProxyPlace;
use serde_json::Value;
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

use crate::demo::Demo;
use crate::{lifeline, proxy, virtax};

pub const KEY: &str = "vx_the-key-of-the-cluster";
pub const RUN: &str = "r-20261228-150000";

/// What is wrong with this cluster, or with its Lifeline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Flaw {
    #[default]
    None,
    /// Lifeline sees that the worker died, and does nothing.
    LifelineSleeps,
    /// Lifeline crashes when the worker dies.
    LifelineCrashes,
    /// The new copy starts without its memory.
    MemoryIsLost,
    /// The worker that lost its power last starts its copy again when it is back.
    OldCopyReturns,
    /// A Lifeline that was killed and started again doesn't notice that it had started a copy already.
    LifelineStartsTwo,
    /// The worker can't be turned off.
    PowerIsStuck,
    /// The worker can't be cut off from the network.
    LinkIsStuck,
    /// Virtax's worker program can't be frozen.
    ProgramRunsOn,
    /// Virtax's worker program runs on worker-1, but virtax hasn't heard from it yet.
    WorkerSeemsDead,
    /// Lifeline starts a new copy without turning the old one's worker off.
    LifelineLeavesThePowerOn,
    /// Lifeline turns the old one's worker off, but only after the new copy has taken some writes.
    LifelineCutsThePowerLate,
    /// Once the worker is off, the first answer about it takes 2 seconds.
    PowerAnswersLate,
    /// Virtax stops answering questions about snapshots before the worker dies, and not just after. But Lifeline keeps
    /// the restored one.
    VirtaxIsSilentEarly,
    /// The same, and the restored snapshot is gone when virtax answers again.
    NobodyKnowsTheSnapshot,
    /// Lifeline takes snapshots, but none is ever ready.
    SnapshotsAreNeverReady,
    /// Our snapshots can't be removed.
    SnapshotsStay,
    /// The strict proxy gives each reply to its client at once.
    ProxyHoldsNothing,
    /// It ends as soon as it is started.
    ProxyDoesNotStart,
}

/// Something that virtax has, as it answers it.
pub struct Thing {
    pub kind: &'static str,
    pub json: Value,
}

pub struct Now {
    pub flaw: Flaw,
    pub files: PathBuf,
    /// Since when each server is on. `None` if it is off.
    pub on: BTreeMap<String, Option<Instant>>,
    /// Whether worker-0 is cut off from the network. No test does that to another server.
    pub cut_off: bool,
    /// Until when virtax calls worker-0 dead, although it is connected again. The program there needs a moment to notice.
    pub unheard: Option<Instant>,
    /// How much longer than usual Lifeline makes sure that a worker is dead, before it cuts its power.
    pub confirm: Duration,
    /// Whether virtax's worker program is frozen on worker-0. A restart of the worker ends that.
    pub frozen: bool,
    /// Whether that slow answer about the power is still to come.
    pub late: bool,
    pub things: Vec<Thing>,
    /// The service, the worker it is on, and the folder with its files.
    pub service: Option<(Demo, String, PathBuf)>,
    /// The service's address, once it had one. The new copy takes it over.
    pub address: Option<String>,
    /// How much of the shared storage.
    pub used: u64,
    /// Whether virtax is too slow to answer questions about our snapshots.
    pub silent: bool,
    /// How many snapshots there were.
    pub count: u32,
    /// How many there were when virtax last said which it has.
    pub told: u32,
    /// The worker that lost its power last, when that really went off, and when virtax called it healthy again, on the
    /// host's clock.
    pub cut: String,
    pub cut_ns: u64,
    pub healthy_ns: u64,
    /// When the new copy could first answer.
    pub taken_over_ns: u64,
}

pub struct Cluster {
    pub now: Arc<Mutex<Now>>,
    pub quorum: Quorum,
    pub plan: Plan,
    folder: TempDir,
    /// What somebody else has in the cluster. A run may not touch it.
    others: Vec<(&'static str, Value)>,
    /// The programs' questions are answered in here.
    _answers: Runtime,
}

impl Cluster {
    pub fn new(flaw: Flaw) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        let bin = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/run/bin");
        for program in ["ask", "vx", "power", "link", "pause", "ssh", "resurgo", "resurgo-proxy"] {
            symlink(bin.join(program), path(program)).unwrap();
        }
        for name in ["files", "processes"] {
            fs::create_dir(path(name)).unwrap();
        }
        fs::write(path("key"), KEY).unwrap();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap();
        let now = Arc::new(Mutex::new(Now {
            flaw,
            files: path("files"),
            on: ["ctl-0", "worker-0", "worker-1"].map(|server| (server.to_owned(), Some(long_ago))).into(),
            cut_off: false,
            unheard: None,
            confirm: Duration::ZERO,
            frozen: false,
            late: flaw == Flaw::PowerAnswersLate,
            things: virtax::somebody_elses(),
            service: None,
            address: None,
            used: 5 << 30,
            silent: false,
            count: 0,
            told: 0,
            cut: "worker-0".into(),
            cut_ns: 0,
            healthy_ns: 0,
            taken_over_ns: 0,
        }));
        let answers = Runtime::new().unwrap();
        let listener = answers.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        fs::write(path("address"), listener.local_addr().unwrap().to_string()).unwrap();
        let router = Router::new().route("/{program}", post(answer)).with_state(now.clone());
        answers.spawn(async { axum::serve(listener, router).await.unwrap() });
        // The ports are always the same, so each cluster has an address of this computer for itself.
        static NEXT: AtomicU8 = AtomicU8::new(0);
        let here = [127, 1 + (std::process::id() % 250) as u8, 0, 1 + NEXT.fetch_add(1, Ordering::Relaxed)];
        let quorum = Quorum {
            lab: Lab {
                vx: Vx::new(&path("vx"), &path("key")).unwrap(),
                power: Power::new(&path("power"), folder.path()).unwrap(),
                link: Link::new(&path("link"), folder.path()).unwrap(),
                pause: Pause::new(&path("pause"), folder.path()).unwrap(),
                servers: Servers::new(path("ssh"), &path("id")),
                host: Host::new(&path("processes"), folder.path()),
            },
            root: path("repository"),
            lifeline: path("resurgo"),
            proxy: ProxyPlace {
                program: path("resurgo-proxy"),
                clients: SocketAddr::new(here.into(), 7701),
                control: SocketAddr::new(here.into(), 7700),
            },
            notes: path("notes"),
            limits: Limits {
                service: Duration::from_secs(20),
                snapshot: Duration::from_secs(20),
                recovery: Duration::from_secs(5),
                away: Duration::from_millis(300),
                nobody: Duration::from_secs(1),
                settle: Duration::from_millis(700),
                worker: Duration::from_secs(20),
                returned: Duration::from_millis(900),
                log: Duration::from_secs(1),
                stopping: Duration::from_secs(5),
                cleaning: Duration::from_secs(20),
                host_bytes: 1 << 20,
                pool_bytes: 20 << 30,
                strict_pool_bytes: 80 << 30,
            },
            live: false,
        };
        let mut cluster = Self { now, quorum, plan: Self::plan(), folder, others: Vec::new(), _answers: answers };
        cluster.others = cluster.things();
        cluster
    }

    fn things(&self) -> Vec<(&'static str, Value)> {
        self.now().things.iter().map(|thing| (thing.kind, thing.json.clone())).collect()
    }

    /// Before a run that needs both workers for itself. There is one of somebody else on worker-1.
    pub fn without_other_machines(mut self) -> Self {
        self.now().things.retain(|thing| thing.kind != "machine");
        self.others = self.things();
        self
    }

    /// There has to be a confirmed write before the last snapshot, or the judge has nothing to compare. So the fault
    /// leaves enough time for that, even if this computer stands still for a second.
    pub fn plan() -> Plan {
        Plan {
            fault_after_ms: 3_000,
            load: Load { clients: 4, timeout_ms: 500, pause_ms: 60, value_bytes: 64 },
            ..Plan::new(RUN.into(), Fault::Power, false, 7, "332681c0a1b2".into())
        }
    }

    /// Each client waits much longer than a snapshot takes. Otherwise, they would all write during every second one, and
    /// if the cut comes after one without writes, nothing is at risk. So many of them, because the cut can also be slow.
    /// The snapshot after the first confirmed writes is ready within 4 seconds. If the cut comes before it, the judge has
    /// nothing to compare. So there is one more second, because this computer can be busy.
    pub fn strict_plan() -> Plan {
        let load = Load { clients: 40, timeout_ms: 5_000, pause_ms: 1_500, value_bytes: 64 };
        Plan { strict: true, fault_after_ms: 5_000, load, ..Self::plan() }
    }

    pub fn run(&self) -> anyhow::Result<Judgement> {
        self.run_until(std::future::pending())
    }

    /// For a run that cleans up after itself, as nearly all do.
    pub fn run_until(&self, stop: impl Future<Output = ()>) -> anyhow::Result<Judgement> {
        let ended = self.end(stop)?;
        assert_eq!(ended.left, None);
        ended.verdict
    }

    /// Nothing here is slow, so these are short.
    pub fn measurement(case: Case) -> Measurement {
        let one = One { round: 1, clients: 4, case };
        let new = Measurement::new(RUN.into(), one, "332681c0a1b2".into());
        Measurement { warm_up_ms: 300, measured_ms: 3_000, ..new }
    }

    pub fn measure(&self, case: Case, stop: impl Future<Output = ()>) -> anyhow::Result<Measured> {
        Runtime::new().unwrap().block_on(self.quorum.measure(&Self::measurement(case), stop))
    }

    pub fn end(&self, stop: impl Future<Output = ()>) -> anyhow::Result<Ended> {
        Runtime::new().unwrap().block_on(self.quorum.run(&self.plan, stop))
    }

    pub fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap()
    }

    /// Waits until this is so, and a moment longer.
    pub fn once(&self, so: fn(&Now) -> bool) -> impl Future<Output = ()> + use<> {
        let now = self.now.clone();
        async move {
            while !so(&now.lock().unwrap()) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn saved(&self) -> Folder {
        Folder::open(&self.quorum.root, RUN).unwrap()
    }

    /// However a run ended, the cluster has to be as before: both workers on, and only somebody else's things in it.
    pub fn assert_clean(&self) {
        let now = self.now();
        assert!(now.on.values().all(Option::is_some), "a server is still off");
        assert!(!now.cut_off, "worker-0 is still cut off from the network");
        assert!(!now.frozen, "virtax's program is still frozen on worker-0");
        assert!(now.service.is_none(), "the service still runs");
        drop(now);
        assert_eq!(self.things(), self.others);
        assert!(!self.path("notes").join(RUN).exists(), "Lifeline's notes are still there");
    }
}

impl Flaw {
    pub fn is_silent_early(self) -> bool {
        matches!(self, Self::VirtaxIsSilentEarly | Self::NobodyKnowsTheSnapshot)
    }
}

impl Now {
    /// Whether virtax gives no answer about our snapshots.
    ///
    /// The real one takes a snapshot every few seconds, so it has always told of the older ones before it is silent. Here
    /// they come so fast that on a slow computer, nobody may have asked in time. Then it still answers once.
    pub fn says_nothing(&self) -> bool {
        self.silent && (self.flaw.is_silent_early() || self.told + 2 >= self.count)
    }

    pub fn is_on(&self, server: &str) -> bool {
        self.on[server].is_some()
    }

    /// Whether anybody can talk to it.
    pub fn is_reached(&self, server: &str) -> bool {
        self.is_on(server) && !(server == "worker-0" && self.cut_off)
    }

    /// Whether virtax hears from it, and can take snapshots there.
    pub fn is_alive(&self, server: &str) -> bool {
        let is_heard = !self.frozen && self.unheard.is_none_or(|until| Instant::now() > until);
        self.is_reached(server) && (server != "worker-0" || is_heard)
    }

    /// Whether virtax calls it healthy, and starts machines there. That takes a moment after it was turned on.
    pub fn is_healthy(&self, server: &str) -> bool {
        self.is_alive(server) && self.on[server].is_some_and(|since| since.elapsed() > virtax::STARTING)
    }

    /// Whether the service answers. After a network cut it runs, but doesn't.
    pub fn answers(&self) -> bool {
        self.service.as_ref().is_some_and(|(_, worker, _)| self.is_reached(worker))
    }

    /// Kills the service, if it runs on this worker.
    pub fn kill_on(&mut self, worker: &str) {
        if let Some((demo, _, _)) = self.service.take_if(|(_, on, _)| on == worker) {
            demo.kill();
        }
    }
}

async fn answer(
    State(now): State<Arc<Mutex<Now>>>,
    Named(program): Named<String>,
    words: String,
) -> (StatusCode, String) {
    let answering = move || {
        let words: Vec<_> = words.lines().collect();
        let mut state = now.lock().unwrap();
        if program == "power" && words[0] == "status" && !state.is_on(words[1]) && std::mem::take(&mut state.late) {
            drop(state);
            std::thread::sleep(Duration::from_secs(2));
            state = now.lock().unwrap();
        }
        match (program.as_str(), words.as_slice()) {
            ("vx", words) => virtax::answer(&mut state, words),
            ("power", [what, server]) => power(&mut state, what, server),
            ("link", [what, server]) => link(&mut state, what, server),
            ("pause", [what, server]) => pause(&mut state, what, server),
            // Where the service really is, for a line that goes to the machine's own address.
            ("ssh", [server]) => match state.is_reached(name_of(server)) {
                true => Ok(state.address.clone().unwrap_or_default()),
                false => Err("no route to host".into()),
            },
            ("kernel", [server]) => Ok(kernel(&state, name_of(server))),
            ("proxy", _) if state.flaw == Flaw::ProxyDoesNotStart => Err("error: cannot listen".into()),
            ("proxy", [process, words @ ..]) => {
                proxy::start(state.flaw, process, words);
                Ok(String::new())
            }
            ("lifeline", [process, settings]) => {
                lifeline::start(now.clone(), process, Path::new(settings));
                Ok(String::new())
            }
            other => Err(format!("the pretend cluster doesn't know {other:?}")),
        }
    };
    match tokio::task::spawn_blocking(answering).await.unwrap() {
        Ok(text) => (StatusCode::OK, text),
        Err(text) => (StatusCode::BAD_REQUEST, text),
    }
}

fn power(now: &mut Now, what: &str, server: &str) -> Result<String, String> {
    match what {
        "status" => {}
        "off" if now.flaw == Flaw::PowerIsStuck => return Err(format!("{server} still runs after being killed")),
        // Lifeline does this too, to be sure. If it is off already, nothing happens.
        "off" if now.is_on(server) => {
            now.kill_on(server);
            now.on.insert(server.into(), None);
            now.frozen &= server != "worker-0";
            (now.cut, now.cut_ns, now.healthy_ns) = (server.into(), now_ns(), 0);
            now.silent = true;
        }
        "on" if !now.is_on(server) => drop(now.on.insert(server.into(), Some(Instant::now()))),
        _ => {}
    }
    Ok(if now.is_on(server) { "on" } else { "off" }.into())
}

fn link(now: &mut Now, what: &str, server: &str) -> Result<String, String> {
    if what != "status" && server == "worker-0" {
        if what == "down" && now.flaw == Flaw::LinkIsStuck {
            return Err(format!("the link of {server} is up, and not down"));
        }
        // After a restart, it is heard as soon as it has started.
        if now.cut_off && what == "up" && now.cut_ns == 0 {
            now.unheard = Some(Instant::now() + Duration::from_secs(3));
        }
        now.cut_off = what == "down";
        now.service.iter().filter(|(_, on, _)| on == server).for_each(|(demo, _, _)| demo.reach(!now.cut_off));
    }
    Ok(if server == "worker-0" && now.cut_off { "down" } else { "up" }.into())
}

/// The real one goes over SSH, which a worker that was just turned on doesn't answer yet.
fn pause(now: &mut Now, what: &str, server: &str) -> Result<String, String> {
    let started = now.on[server].is_some_and(|since| since.elapsed() > virtax::STARTING);
    if what != "status" && !(started && now.is_reached(server)) {
        return Err(format!("the pause of {server} is unknown, and not {what}"));
    }
    if what == "on" && now.flaw == Flaw::ProgramRunsOn {
        return Err(format!("the pause of {server} is off, and not on"));
    }
    if what != "status" && server == "worker-0" {
        now.frozen = what == "on";
    }
    Ok(match () {
        () if !started => "unknown",
        () if server == "worker-0" && now.frozen => "on",
        () => "off",
    }
    .into())
}

fn name_of(server: &str) -> &'static str {
    match server {
        "ubuntu@10.77.0.10" => "ctl-0",
        "ubuntu@10.77.0.20" => "worker-0",
        "ubuntu@10.77.0.21" => "worker-1",
        _ => panic!("{server} is not a server"),
    }
}

/// With the flaw, the old copy starts a moment after its worker is healthy, and not at once.
fn kernel(now: &Now, worker: &str) -> String {
    let runs = |thing: &&Thing| thing.kind == "machine" && thing.json["on"] == worker;
    let back = now.healthy_ns > 0 && now_ns() > now.healthy_ns + 500_000_000;
    let restarted = worker == now.cut && now.flaw == Flaw::OldCopyReturns && back;
    // Virtax only knows the new copy.
    let left = worker == "worker-0" && now.flaw == Flaw::LifelineLeavesThePowerOn && now.taken_over_ns > 0;
    let second = worker == "worker-1" && now.flaw == Flaw::LifelineStartsTwo && now.taken_over_ns > 0;
    let more: usize = [restarted, left, second].map(usize::from).iter().sum();
    let machines = now.things.iter().filter(runs).count() + more;
    (0..machines).map(|number| format!("{}-12\n", 4_000 + number)).chain(["exits\n".into()]).collect()
}
