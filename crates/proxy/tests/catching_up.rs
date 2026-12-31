//! Catching up, over real HTTP, against a service whose every answer depends on all writes before it.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::http::Method;
use axum::routing::any;
use resurgo_proxy::catch_up::{CatchUp, Heard};
use resurgo_proxy::{Limits, Proxy, Settings};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

/// The same numbers for the same seed.
#[derive(Clone)]
struct Dice(Arc<AtomicU64>);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(Arc::new(AtomicU64::new(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)))
    }

    fn below(&self, limit: u64) -> u64 {
        let step = |x: u64| {
            let x = x ^ (x << 13);
            let x = x ^ (x >> 7);
            x ^ (x << 17)
        };
        let last = self.0.try_update(Ordering::SeqCst, Ordering::SeqCst, |x| Some(step(x))).unwrap();
        (step(last) >> 11) % limit
    }

    async fn nap(&self, most_us: u64) {
        let us = self.below(most_us + 1);
        if us > 0 {
            sleep(Duration::from_micros(us)).await;
        }
    }
}

/// The machine: what is in its memory, and whether its server has power.
#[derive(Default)]
struct Machine {
    writes: Vec<String>,
    /// Goes up with each new copy. Whatever an old one still had to say is never heard.
    copy: u64,
    is_dead: bool,
    /// Its answers have the time in them, so it never says the same thing twice.
    is_moody: bool,
    said: u64,
    /// One in so many writes is cut off instead of answered, and half of those were not carried out. 0 for none.
    breaks: u64,
}

/// An answer that breaks off.
struct Broken;

impl HttpBody for Broken {
    type Data = axum::body::Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Self::Data>, Self::Error>>> {
        Poll::Ready(Some(Err(std::io::ErrorKind::ConnectionReset.into())))
    }
}

/// Where the service listens, and the task of the copy that does.
type Serving = (SocketAddr, JoinHandle<std::io::Result<()>>);

#[derive(Clone)]
struct World {
    machine: Arc<Mutex<Machine>>,
    serving: Arc<Mutex<Option<Serving>>>,
    dice: Dice,
    /// The longest nap before and after each write, in µs.
    slowness: u64,
}

impl World {
    fn new(seed: u64, slowness: u64) -> Self {
        Self { machine: Arc::default(), serving: Arc::default(), dice: Dice::new(seed), slowness }
    }

    fn machine(&self) -> MutexGuard<'_, Machine> {
        self.machine.lock().unwrap()
    }

    /// Runs `act` on the machine, or never comes back when its server is gone.
    async fn on<T>(&self, copy: u64, act: impl FnOnce(&mut Machine) -> T) -> T {
        {
            let mut machine = self.machine();
            if !machine.is_dead && machine.copy == copy {
                return act(&mut machine);
            }
        }
        std::future::pending().await
    }

    fn power_cut(&self) {
        self.machine().is_dead = true;
    }

    async fn start_from(&self, snapshot: &[String]) {
        let (address, old) = self.serving.lock().unwrap().take().unwrap();
        let listener = listen(address);
        // What was sent to the old copy and not read yet is gone with it. However slow this computer is, the new copy
        // must never get to see it.
        old.abort();
        let _ = old.await;
        {
            let mut machine = self.machine();
            machine.writes = snapshot.to_vec();
            machine.copy += 1;
            machine.is_dead = false;
        }
        self.serve(listener);
    }

    /// The copy that runs now answers whoever connects to `listener`.
    fn serve(&self, listener: TcpListener) {
        let copy = self.machine().copy;
        let address = listener.local_addr().unwrap();
        let router = Router::new().fallback(any(answer)).with_state((self.clone(), copy));
        *self.serving.lock().unwrap() = Some((address, tokio::spawn(axum::serve(listener, router).into_future())));
    }
}

async fn serve(router: Router) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(axum::serve(listener, router).into_future());
    address
}

/// The next copy listens on the same port before the last one stops, so nobody else can get it in between.
fn listen(address: SocketAddr) -> TcpListener {
    let socket = TcpSocket::new_v4().unwrap();
    socket.set_reuseport(true).unwrap();
    socket.bind(address).unwrap();
    socket.listen(1024).unwrap()
}

/// A write is answered with its place among all writes and with the one before it. A read is answered with how many
/// there are.
async fn answer(State((world, copy)): State<(World, u64)>, request: Request) -> Body {
    let (parts, body) = request.into_parts();
    let body = String::from_utf8(axum::body::to_bytes(body, 1 << 20).await.unwrap().to_vec()).unwrap();
    let breaks = {
        let breaks = world.machine().breaks;
        parts.method != Method::GET && breaks > 0 && world.dice.below(breaks) == 0
    };
    let is_lost = breaks && world.dice.below(2) == 0;
    world.dice.nap(world.slowness).await;
    let said = world.on(copy, |machine| {
        if is_lost {
            return String::new();
        }
        machine.said += 1;
        if parts.method == Method::GET {
            return machine.writes.len().to_string();
        }
        let before = machine.writes.last().cloned().unwrap_or_default();
        machine.writes.push(body);
        let mood = if machine.is_moody { machine.said } else { 0 };
        format!("{} {before} {mood}", machine.writes.len() - 1)
    });
    let said = said.await;
    world.dice.nap(world.slowness).await;
    world.on(copy, |_| if breaks { Body::new(Broken) } else { Body::from(said) }).await
}

fn service(world: &World) -> SocketAddr {
    let listener = listen(SocketAddr::from(([127, 0, 0, 1], 0)));
    let address = listener.local_addr().unwrap();
    world.serve(listener);
    address
}

struct Running {
    clients: SocketAddr,
    control: SocketAddr,
}

async fn proxy(world: &World, limits: Limits) -> Running {
    let target = format!("http://{}", service(world));
    let settings = Settings { target, service_timeout: Duration::from_secs(5), hold: false, limits };
    let proxy = Proxy::new(settings).unwrap();
    Running { clients: serve(proxy.clone().clients()).await, control: serve(proxy.control()).await }
}

/// One connection that stays open. If it breaks, the test fails.
struct Line(TcpStream);

impl Line {
    async fn to(address: SocketAddr) -> Self {
        Self(TcpStream::connect(address).await.unwrap())
    }

    async fn ask(&mut self, method: &str, path: &str, body: &str) -> (u16, String) {
        let length = body.len();
        let request = format!("{method} {path} HTTP/1.1\r\nhost: test\r\ncontent-length: {length}\r\n\r\n{body}");
        self.0.write_all(request.as_bytes()).await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(self.0.read_u8().await.expect("the connection was closed"));
        }
        let head = String::from_utf8(head).unwrap().to_lowercase();
        let length =
            head.split("content-length: ").nth(1).map_or(0, |rest| rest.split("\r\n").next().unwrap().parse().unwrap());
        let mut body = vec![0; length];
        self.0.read_exact(&mut body).await.unwrap();
        (head[9..12].parse().unwrap(), String::from_utf8(body).unwrap())
    }
}

async fn call(running: &Running, path: &str) -> (u16, String) {
    let method = if ["/v1/waiting", "/v1/covered"].contains(&path) { "GET" } else { "POST" };
    Line::to(running.control).await.ask(method, path, "").await
}

/// Takes a snapshot, as Lifeline does.
async fn snapshot(running: &Running, world: &World, number: u64) -> Vec<String> {
    assert_eq!(call(running, &format!("/v1/snapshot/{number}/starting")).await.0, 204);
    let taken = world.machine().writes.clone();
    assert_eq!(call(running, &format!("/v1/snapshot/{number}/ready")).await.0, 204);
    taken
}

fn index(answer: &(u16, String)) -> usize {
    assert_eq!(answer.0, 200, "{answer:?}");
    answer.1.split(' ').next().unwrap().parse().unwrap()
}

#[tokio::test]
async fn a_new_copy_hears_again_what_came_after_its_snapshot() {
    let world = World::new(1, 0);
    let running = proxy(&world, Limits::default()).await;
    snapshot(&running, &world, 1).await;
    let mut client = Line::to(running.clients).await;
    assert_eq!(index(&client.ask("POST", "/", "a").await), 0);
    let taken = snapshot(&running, &world, 2).await;
    assert_eq!(taken, ["a"]);
    assert_eq!(index(&client.ask("POST", "/", "b").await), 1);
    assert_eq!(index(&client.ask("POST", "/", "c").await), 2);

    world.power_cut();
    let waiting = tokio::spawn(async move { (client.ask("POST", "/", "d").await, client) });
    sleep(Duration::from_millis(50)).await;
    assert_eq!(call(&running, "/v1/covered").await, (200, "[1, 2]\n".to_owned()));
    assert_eq!(call(&running, "/v1/recovering/mch_2").await.0, 204);
    world.start_from(&taken).await;
    // b and c were answered before, d was under way. No client writes d again.
    let heard = (200, "{\"writes\":3,\"differed\":0}\n".to_owned());
    assert_eq!(call(&running, "/v1/recovered/mch_2/2").await, heard);
    let (answer, mut client) = waiting.await.unwrap();
    assert_eq!(index(&answer), 3, "it got its answer over the same connection");
    assert_eq!(index(&client.ask("POST", "/", "e").await), 4);
    assert_eq!(world.machine().writes, ["a", "b", "c", "d", "e"]);

    // Lifeline was restarted and asks again. Nothing may be told twice.
    assert_eq!(call(&running, "/v1/recovering/mch_2").await.0, 204);
    assert_eq!(call(&running, "/v1/recovered/mch_2/2").await, heard);
    assert_eq!(world.machine().writes, ["a", "b", "c", "d", "e"]);
}

#[tokio::test]
async fn nothing_goes_out_before_the_first_snapshot_is_ready() {
    let world = World::new(2, 0);
    let running = proxy(&world, Limits { patience: Duration::from_millis(300), ..Limits::default() }).await;
    assert_eq!(call(&running, "/v1/waiting").await.0, 200, "so the first snapshot is due at once");
    let mut client = Line::to(running.clients).await;
    assert_eq!(client.ask("POST", "/", "a").await.0, 503);
    assert_eq!(client.ask("GET", "/", "").await.0, 502);
    assert_eq!(call(&running, "/v1/snapshot/1/starting").await.0, 204);
    assert_eq!(client.ask("POST", "/", "b").await.0, 503);
    assert_eq!(call(&running, "/v1/snapshot/1/ready").await.0, 204);
    assert_eq!(index(&client.ask("POST", "/", "c").await), 0, "a and b were given up before the service got them");
}

#[tokio::test]
async fn a_service_that_never_says_the_same_thing_twice_is_found_out() {
    let world = World::new(3, 0);
    world.machine().is_moody = true;
    let running = proxy(&world, Limits::default()).await;
    let taken = snapshot(&running, &world, 1).await;
    let mut client = Line::to(running.clients).await;
    for body in ["a", "b"] {
        index(&client.ask("POST", "/", body).await);
    }
    world.power_cut();
    call(&running, "/v1/recovering/mch_2").await;
    world.start_from(&taken).await;
    let heard = call(&running, "/v1/recovered/mch_2/1").await;
    assert_eq!(heard.1, "{\"writes\":2,\"differed\":2}\n");
}

#[tokio::test]
async fn going_back_on_purpose_forgets_what_came_after() {
    let world = World::new(4, 0);
    let running = proxy(&world, Limits::default()).await;
    let taken = snapshot(&running, &world, 1).await;
    let mut client = Line::to(running.clients).await;
    index(&client.ask("POST", "/", "a mistake").await);
    call(&running, "/v1/recovering/mch_2").await;
    world.start_from(&taken).await;
    assert_eq!(call(&running, "/v1/recovered/mch_2/none").await.0, 200);
    assert_eq!(call(&running, "/v1/covered").await.1, "[]\n");
    snapshot(&running, &world, 2).await;
    assert_eq!(index(&client.ask("POST", "/", "b").await), 0);
    assert_eq!(world.machine().writes, ["b"]);
}

/// The server of mch_2 dies too, and what Lifeline had asked for mch_2 only arrives once mch_3 is taking over.
#[tokio::test]
async fn a_late_call_for_an_older_copy_changes_nothing() {
    let world = World::new(8, 3000);
    let running = proxy(&world, Limits::default()).await;
    let taken = snapshot(&running, &world, 1).await;
    let mut client = Line::to(running.clients).await;
    for body in ["a", "b", "c"] {
        index(&client.ask("POST", "/", body).await);
    }
    snapshot(&running, &world, 2).await;
    for body in ["d", "e", "f", "g", "h"] {
        index(&client.ask("POST", "/", body).await);
    }
    world.power_cut();
    assert_eq!(call(&running, "/v1/recovering/mch_2").await.0, 204);
    assert_eq!(call(&running, "/v1/recovering/mch_3").await.0, 204);
    world.start_from(&taken).await;
    let control = running.control;
    let newest = tokio::spawn(async move { Line::to(control).await.ask("POST", "/v1/recovered/mch_3/1", "").await });
    sleep(Duration::from_millis(5)).await;
    // From snapshot 2, mch_3 would not hear a, b and c, and clients would already read from it.
    assert_eq!(call(&running, "/v1/recovered/mch_2/2").await.0, 409);
    assert_eq!(call(&running, "/v1/recovering/mch_2").await.0, 204);
    assert_eq!(newest.await.unwrap(), (200, "{\"writes\":8,\"differed\":0}\n".to_owned()));
    assert_eq!(index(&client.ask("POST", "/", "i").await), 8, "clients reach mch_3");
    assert_eq!(world.machine().writes, ["a", "b", "c", "d", "e", "f", "g", "h", "i"]);
}

/// Snapshot 2 did not start, so mch_2 runs from snapshot 1. Only then does the proxy hear that snapshot 2 is ready.
#[tokio::test]
async fn a_late_word_about_a_snapshot_takes_nothing_from_a_copy_that_catches_up() {
    let world = World::new(9, 3000);
    let running = proxy(&world, Limits { bytes: 6 * (4 + 1), ..Limits::default() }).await;
    let taken = snapshot(&running, &world, 1).await;
    let mut client = Line::to(running.clients).await;
    for body in ["aaaa", "bbbb", "cccc", "dddd", "eeee"] {
        index(&client.ask("POST", "/", body).await);
    }
    assert_eq!(call(&running, "/v1/snapshot/2/starting").await.0, 204);
    world.power_cut();
    let waiting = tokio::spawn(async move { (client.ask("POST", "/", "ffffffffffff").await, client) });
    sleep(Duration::from_millis(20)).await;
    assert_eq!(call(&running, "/v1/recovering/mch_2").await.0, 204);
    world.start_from(&taken).await;
    let control = running.control;
    let newest = tokio::spawn(async move { Line::to(control).await.ask("POST", "/v1/recovered/mch_2/1", "").await });
    sleep(Duration::from_millis(5)).await;
    assert_eq!(call(&running, "/v1/snapshot/2/ready").await.0, 204);
    assert_eq!(newest.await.unwrap(), (200, "{\"writes\":5,\"differed\":0}\n".to_owned()));
    let (answer, _client) = waiting.await.unwrap();
    assert_eq!(index(&answer), 5);
}

/// Nobody can say whether the new copy carried that write out, and to ask twice could do it twice.
#[tokio::test]
async fn a_write_that_breaks_off_during_the_catch_up_is_reported() {
    let world = World::new(10, 0);
    let running = proxy(&world, Limits::default()).await;
    let taken = snapshot(&running, &world, 1).await;
    let mut client = Line::to(running.clients).await;
    for body in ["a", "b", "c"] {
        index(&client.ask("POST", "/", body).await);
    }
    world.power_cut();
    call(&running, "/v1/recovering/mch_2").await;
    world.start_from(&taken).await;
    world.machine().breaks = 1;
    let heard = call(&running, "/v1/recovered/mch_2/1").await;
    assert_eq!(heard, (200, "{\"writes\":3,\"differed\":3}\n".to_owned()));
}

#[tokio::test]
async fn a_snapshot_that_is_not_known_is_refused() {
    let world = World::new(5, 0);
    let running = proxy(&world, Limits::default()).await;
    snapshot(&running, &world, 5).await;
    assert_eq!(call(&running, "/v1/snapshot/5/starting").await.0, 409, "that number was used");
    assert_eq!(call(&running, "/v1/snapshot/6/starting").await.0, 204);
    assert_eq!(call(&running, "/v1/snapshot/6/failed").await.0, 204);
    assert_eq!(call(&running, "/v1/covered").await.1, "[5]\n");
    assert_eq!(call(&running, "/v1/recovered/mch_2/6").await.0, 409);
    assert_eq!(call(&running, "/v1/recovered/mch_2/six").await.0, 400);
    assert_eq!(call(&running, "/v1/snapshot/7/begin").await.0, 404);
}

#[tokio::test]
async fn many_writes_make_the_next_snapshot_due_and_too_many_wait_for_it() {
    let world = World::new(6, 0);
    let running = proxy(&world, Limits { writes: 3, bytes: 6 * (4 + 1), ..Limits::default() }).await;
    snapshot(&running, &world, 1).await;
    let due = async || timeout(Duration::from_millis(50), call(&running, "/v1/waiting")).await.is_ok();
    let mut client = Line::to(running.clients).await;
    for (count, body) in ["aaaa", "bbbb", "cccc"].into_iter().enumerate() {
        assert!(!due().await, "after {count} writes");
        client.ask("POST", "/", body).await;
    }
    assert!(due().await);
    for body in ["dddd", "eeee", "ffff"] {
        client.ask("POST", "/", body).await;
    }
    let mut late = tokio::spawn(async move { client.ask("POST", "/", "gggg").await });
    assert!(timeout(Duration::from_millis(100), &mut late).await.is_err(), "six are the most that may be unsafe");
    snapshot(&running, &world, 2).await;
    assert_eq!(index(&late.await.unwrap()), 6);
}

/// Clients write and read all the time while servers die at random moments: during a snapshot, during a write, and
/// while a new copy is still catching up.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_a_client_was_told_is_still_true_after_any_power_cuts() {
    // Only a few at a time, or on a slow computer each of them would seem to hang.
    let turns = Arc::new(Semaphore::new(8));
    let mut seeds = Vec::new();
    for seed in 100..160 {
        let turns = turns.clone();
        seeds.push(tokio::spawn(async move {
            let _turn = turns.acquire_owned().await.unwrap();
            timeout(Duration::from_secs(60), one_history(seed)).await
        }));
    }
    let mut heard = 0;
    for (seed, history) in (100..).zip(seeds) {
        heard += history.await.unwrap().unwrap_or_else(|_| panic!("seed {seed} hangs"));
    }
    assert!(heard > 200, "only {heard} writes were heard again, so this shows little");
}

/// The snapshots to catch up from. One that began just before a power cut may not have been taken.
async fn usable(running: &Running, taken: &BTreeMap<u64, Vec<String>>) -> Vec<u64> {
    let covered = call(running, "/v1/covered").await.1;
    let covered = covered.trim_matches(['[', ']', '\n']).split(", ").filter_map(|one| one.parse().ok());
    covered.filter(|one| taken.contains_key(one)).collect()
}

async fn one_history(seed: u64) -> u64 {
    let world = World::new(seed, 300);
    let dice = Dice::new(seed + 1000);
    let running = proxy(&world, Limits { writes: 40, ..Limits::default() }).await;
    let mut clients = Vec::new();
    for client in 0..5 {
        let (address, dice) = (running.clients, dice.clone());
        clients.push(tokio::spawn(async move {
            let mut line = Line::to(address).await;
            let mut told = Vec::new();
            for number in 0..60 {
                dice.nap(1500).await;
                let write = format!("c{client}-{number}");
                let place = index(&line.ask("POST", "/", &write).await);
                told.push((place, write));
                if dice.below(3) == 0 {
                    let seen = index(&line.ask("GET", "/", "").await);
                    assert!(seen > place, "seed {seed}: a read does not know of a write that was confirmed before it");
                }
            }
            told
        }));
    }

    let mut snapshots: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    let mut heard = 0;
    let mut number = 0;
    let mut copy = 1;
    while !clients.iter().all(|client| client.is_finished()) {
        number += 1;
        // The server may die at any point of this, so each wait is cut short by the power cut.
        let dies_after = Duration::from_micros(dice.below(12_000));
        let cycle = async {
            dice.nap(3000).await;
            let begun = call(&running, &format!("/v1/snapshot/{number}/starting")).await;
            assert_eq!(begun.0, 204);
            dice.nap(500).await;
            let taken = world.machine().writes.clone();
            snapshots.insert(number, taken);
            dice.nap(1500).await;
            let what = if dice.below(6) == 0 { "failed" } else { "ready" };
            if what == "failed" {
                // Lifeline never goes back to one that failed, even if the proxy has not heard of that yet.
                snapshots.remove(&number);
            }
            call(&running, &format!("/v1/snapshot/{number}/{what}")).await;
        };
        let died = timeout(dies_after, cycle).await.is_err();
        if !died || usable(&running, &snapshots).await.is_empty() {
            // Before the first snapshot nothing can be lost, because nothing was confirmed.
            continue;
        }
        world.power_cut();
        // Now and then the new server dies too, before the copy on it has caught up.
        loop {
            dice.nap(2000).await;
            copy += 1;
            // First of all, or a late word about a newer snapshot could make the proxy forget the chosen one.
            assert_eq!(call(&running, &format!("/v1/recovering/mch_{copy}")).await.0, 204);
            let there = usable(&running, &snapshots).await;
            let chosen = &there[there.len() - 1 - dice.below(there.len().min(3) as u64) as usize];
            world.start_from(&snapshots[chosen]).await;
            let path = format!("/v1/recovered/mch_{copy}/{chosen}");
            if dice.below(3) == 0 {
                let soon = Duration::from_micros(dice.below(3000));
                let _ = timeout(soon, call(&running, &path)).await;
                world.power_cut();
                continue;
            }
            let answer = call(&running, &path).await;
            assert_eq!(answer.0, 200, "seed {seed}: {answer:?}");
            assert!(answer.1.ends_with("\"differed\":0}\n"), "seed {seed}: {answer:?}");
            heard += answer.1["{\"writes\":".len()..].split(',').next().unwrap().parse::<u64>().unwrap();
            break;
        }
    }

    let end = world.machine().writes.clone();
    let mut all = Vec::new();
    for client in clients {
        let told = client.await.unwrap_or_else(|error| panic!("seed {seed}: {error}"));
        for (place, write) in told {
            assert_eq!(end.get(place), Some(&write), "seed {seed}: a client was told that {write} is at {place}");
            all.push(write);
        }
    }
    assert_eq!(all.len(), end.len(), "seed {seed}: something was carried out twice");
    heard
}

/// The same with everything else that can go wrong between Lifeline, the proxy and the clients: calls that arrive late,
/// twice or for a copy that was replaced since, a log that is nearly full, and clients that hang up. In every other
/// history, the service also breaks connections off.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn late_calls_a_full_log_and_clients_that_hang_up_change_nothing() {
    let turns = Arc::new(Semaphore::new(8));
    let mut seeds = Vec::new();
    let first: u64 = std::env::var("FIRST_SEED").map_or(1000, |seed| seed.parse().unwrap());
    let many: u64 = std::env::var("SEEDS").map_or(24, |many| many.parse().unwrap());
    for seed in first..first + many {
        let turns = turns.clone();
        seeds.push(tokio::spawn(async move {
            let _turn = turns.acquire_owned().await.unwrap();
            timeout(Duration::from_secs(60), a_messy_history(seed)).await
        }));
    }
    let (mut heard, mut late) = (0, 0);
    for (seed, history) in (first..).zip(seeds) {
        let one = history.await.unwrap().unwrap_or_else(|_| panic!("seed {seed} hangs"));
        heard += one.0;
        late += one.1;
    }
    println!("{heard} writes heard again, {late} late calls");
    assert!(heard > 3 * many && late > 3 * many, "{heard} writes heard again and {late} late calls show little");
}

/// One client. Answers what it was told, and what it does not know the fate of.
async fn a_client(name: u64, address: SocketAddr, dice: Dice, breaks: bool) -> (Vec<(usize, String)>, Vec<String>) {
    let mut line = Line::to(address).await;
    let (mut told, mut unsure) = (Vec::new(), Vec::new());
    for number in 0..60 {
        dice.nap(1500).await;
        let write = format!("c{name}-{number:02}");
        if dice.below(12) == 0 {
            let soon = Duration::from_micros(dice.below(3000));
            let _ = timeout(soon, line.ask("POST", "/", &write)).await;
            line = Line::to(address).await;
            unsure.push(write);
            continue;
        }
        let answer = line.ask("POST", "/", &write).await;
        if breaks && answer.0 == 502 {
            unsure.push(write);
            continue;
        }
        let place = index(&answer);
        told.push((place, write));
        if !breaks && dice.below(3) == 0 {
            let seen = index(&line.ask("GET", "/", "").await);
            assert!(seen > place, "a read does not know of a write that was confirmed before it");
        }
    }
    (told, unsure)
}

/// Answers how many writes were heard again, and how many calls came late.
async fn a_messy_history(seed: u64) -> (u64, u64) {
    let breaks = seed % 2 == 1;
    let world = World::new(seed, 300);
    world.machine().breaks = if breaks { 15 } else { 0 };
    let dice = Dice::new(seed + 1000);
    // Each write takes 6 bytes.
    let limits = Limits { writes: 10, bytes: 6 * (8 + dice.below(40) as usize), ..Limits::default() };
    let running = Arc::new(proxy(&world, limits).await);
    let clients = (0..5).map(|name| tokio::spawn(a_client(name, running.clients, dice.clone(), breaks)));
    let clients: Vec<_> = clients.collect();

    let mut late = Vec::new();
    let mut later = |path: String| {
        let (running, dice) = (running.clone(), dice.clone());
        late.push(tokio::spawn(async move {
            dice.nap(8000).await;
            call(&running, &path).await;
        }));
    };
    let mut snapshots: BTreeMap<u64, Vec<String>> = BTreeMap::new();
    let mut asked: Vec<String> = Vec::new();
    let (mut heard, mut number, mut copy) = (0, 0, 1);
    while !clients.iter().all(|client| client.is_finished()) {
        number += 1;
        let dies_after = Duration::from_micros(dice.below(12_000));
        let mut is_told = false;
        let cycle = async {
            dice.nap(3000).await;
            if call(&running, &format!("/v1/snapshot/{number}/starting")).await.0 != 204 {
                return;
            }
            dice.nap(500).await;
            let taken = world.machine().writes.clone();
            snapshots.insert(number, taken);
            dice.nap(1500).await;
            match dice.below(6) {
                0 => {
                    is_told = true;
                    call(&running, &format!("/v1/snapshot/{number}/failed")).await;
                }
                1..=3 => {
                    is_told = true;
                    call(&running, &format!("/v1/snapshot/{number}/ready")).await;
                }
                _ => {}
            }
        };
        let died = timeout(dies_after, cycle).await.is_err();
        if !is_told && snapshots.contains_key(&number) {
            later(format!("/v1/snapshot/{number}/ready"));
        }
        if dice.below(4) == 0 {
            later(format!("/v1/snapshot/{}/starting", number - dice.below(2)));
        }
        if !died || usable(&running, &snapshots).await.is_empty() {
            continue;
        }
        world.power_cut();
        loop {
            dice.nap(2000).await;
            copy += 1;
            let there = usable(&running, &snapshots).await;
            if there.is_empty() {
                // Only before the first snapshot is ready, so nothing was confirmed. A person has to choose one.
                call(&running, &format!("/v1/recovering/mch_{copy}")).await;
                world.start_from(snapshots.last_key_value().unwrap().1).await;
                assert_eq!(call(&running, &format!("/v1/recovered/mch_{copy}/none")).await.0, 200);
                break;
            }
            let chosen = &there[there.len() - 1 - dice.below(there.len().min(3) as u64) as usize];
            assert_eq!(call(&running, &format!("/v1/recovering/mch_{copy}")).await.0, 204);
            // See `a_write_that_breaks_off_during_the_catch_up_is_reported`.
            world.machine().breaks = 0;
            // What Lifeline had asked for an older copy only arrives now.
            for old in asked.iter().rev().take(4).filter(|_| dice.below(3) == 0) {
                later(old.clone());
            }
            world.start_from(&snapshots[chosen]).await;
            let path = format!("/v1/recovered/mch_{copy}/{chosen}");
            asked.extend([format!("/v1/recovering/mch_{copy}"), path.clone()]);
            if dice.below(3) == 0 {
                let soon = Duration::from_micros(dice.below(3000));
                let _ = timeout(soon, call(&running, &path)).await;
                world.power_cut();
                continue;
            }
            if dice.below(3) == 0 {
                later(path.clone());
            }
            let answer = call(&running, &path).await;
            if answer.0 == 409 && answer.1.contains("is not known here") {
                // A late call made the log forget this snapshot. Refused, so nothing is lost: it takes another one.
                world.power_cut();
                continue;
            }
            assert_eq!(answer.0, 200, "seed {seed}: {answer:?}");
            assert!(breaks || answer.1.ends_with("\"differed\":0}\n"), "seed {seed}: {answer:?}");
            world.machine().breaks = if breaks { 15 } else { 0 };
            heard += answer.1["{\"writes\":".len()..].split(',').next().unwrap().parse::<u64>().unwrap();
            break;
        }
    }
    let calls = late.len() as u64;
    for call in late {
        call.await.unwrap();
    }

    // It still works after all that.
    world.machine().breaks = 0;
    snapshot(&running, &world, number + 1).await;
    let mut line = Line::to(running.clients).await;
    index(&timeout(Duration::from_secs(10), line.ask("POST", "/", "the end")).await.expect("no answer at the end"));

    let end = world.machine().writes.clone();
    let mut known = BTreeMap::from([("the end".to_owned(), None)]);
    for client in clients {
        let (told, unsure) = client.await.unwrap_or_else(|error| panic!("seed {seed}: {error}"));
        known.extend(told.into_iter().map(|(place, write)| (write, Some(place))));
        known.extend(unsure.into_iter().map(|write| (write, None)));
    }
    let mut places: BTreeMap<&String, usize> = BTreeMap::new();
    for (place, write) in end.iter().enumerate() {
        assert!(known.contains_key(write), "seed {seed}: nobody sent {write}");
        assert_eq!(places.insert(write, place), None, "seed {seed}: {write} was carried out twice");
    }
    for (write, told) in &known {
        let Some(told) = told else { continue };
        let place = places.get(write).unwrap_or_else(|| panic!("seed {seed}: {write} was confirmed, and is lost"));
        // A write that broke off may be carried out by one copy and not by another, so the places after it can move.
        assert!(breaks || place == told, "seed {seed}: a client was told that {write} is at {told}, not {place}");
    }
    (heard, calls)
}

#[tokio::test]
async fn the_log_forgets_what_no_snapshot_needs() {
    let world = World::new(7, 0);
    let address = service(&world);
    let service = resurgo_proxy::service::Service::new(&format!("http://{address}"), Duration::from_secs(1)).unwrap();
    let log = CatchUp::start(Arc::new(service), Limits::default());
    for number in 1..=9 {
        assert!(log.starting(number).await);
        log.ready(number);
    }
    assert_eq!(log.covered().await, [6, 7, 8, 9]);
    assert_eq!(log.recovered("mch_2", Some(9)).await, Ok(Heard::default()));
    assert!(log.recovered("mch_3", Some(5)).await.is_err());
}
