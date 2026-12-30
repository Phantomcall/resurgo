//! What the `resurgo` command prints. It fits in 80 columns, and says the same without colour.

use std::fmt::Write;
use std::io::IsTerminal;
use std::path::Path;
use std::time::Duration;

use jiff::Timestamp;

use crate::cluster::PROTECT;
use crate::journal::{Outcome, Recovery, Step};
use crate::status::{MachineStatus, State, Status};

const WIDTH: usize = 80;
/// Lifeline raises an alert when there is no snapshot for this long, see `snapshots.rs`.
const LATE: Duration = Duration::from_secs(30);
/// How long the last recovery of a machine is worth a line.
const RECENT: Duration = Duration::from_secs(24 * 60 * 60);

/// Something went wrong. It cannot be made without saying what the reader should do next.
#[derive(Debug)]
pub struct Trouble {
    what: String,
    why: Option<String>,
    next: String,
}

impl Trouble {
    pub fn new(what: impl Into<String>, next: impl Into<String>) -> Self {
        Self { what: what.into(), why: None, next: next.into() }
    }

    /// The error's own first line becomes the headline, and its causes the reason.
    pub fn from(error: &anyhow::Error, next: impl Into<String>) -> Self {
        let causes: Vec<_> = error.chain().skip(1).map(|cause| cause.to_string().trim_end().to_owned()).collect();
        Self { why: Some(causes.join(": ")).filter(|why| !why.is_empty()), ..Self::new(error.to_string(), next) }
    }

    /// Something about the directory where Lifeline keeps its state.
    pub fn with_state(error: &anyhow::Error, state_dir: &Path) -> Self {
        let dir = state_dir.display();
        let io = error.chain().find_map(|cause| cause.downcast_ref::<std::io::Error>()).map(std::io::Error::kind);
        let next = if error.chain().any(|cause| cause.is::<serde_json::Error>()) {
            "move that file to another folder, then try again. Resurgo goes on without what is in it".to_owned()
        } else if io == Some(std::io::ErrorKind::PermissionDenied) {
            format!("make {dir} yours: `sudo mkdir -p {dir}`, then `sudo chown \"$USER\" {dir}`")
        } else {
            format!("check {dir}, and that its disk is not full. The settings file names another place with state_dir")
        };
        Self::from(error, next)
    }

    /// A restore by hand that did not work.
    pub fn restoring(ended: &Recovery) -> Self {
        let name = &ended.machine;
        let again = format!("run `resurgo restore {name}` again");
        let (what, next) = if !ended.refused {
            // For protection there may be nothing to do, but this person still wants the restore.
            (title(ended), Recovery { may_retry: false, ..ended.clone() }.advice())
        } else {
            let next = if ended.old.id.is_empty() {
                "check the name, then try again".to_owned()
            } else if ended.point.is_some() {
                format!("bring a worker back or free some room on one, then {again}")
            } else if ended.only_point.is_some() {
                "leave `--point` out to use the newest snapshot".to_owned()
            } else {
                format!("wait until `resurgo status` shows a new snapshot of {name}, then {again}")
            };
            (format!("{name} was not restored, and nothing was changed"), next)
        };
        Self { why: ended.reason.as_deref().and_then(reason), ..Self::new(what, next) }
    }
}

/// Virtax's own message can be empty, and then Lifeline's sentence ends in a colon.
fn reason(text: &str) -> Option<String> {
    let text = text.trim_end_matches([' ', ':', '.', '\n']);
    (!text.is_empty()).then(|| text.to_owned())
}

/// What a recovery that failed means for its machine.
fn title(failed: &Recovery) -> String {
    let name = &failed.machine;
    if failed.restarted {
        format!("{name} restarted and lost its memory")
    } else if failed.step() == Step::Rerouting {
        format!("{name} was restored, but does not answer")
    } else {
        format!("{name} was not restored")
    }
}

/// What a step does, so that nobody has to know its name.
fn doing(step: Step, recovery: &Recovery) -> String {
    let (name, or) = (&recovery.machine, |worker: &Option<String>, other: &str| worker.clone().unwrap_or(other.into()));
    match step {
        Step::Suspected => format!("virtax says that {} is dead", or(&recovery.from, "its worker")),
        Step::Fencing if recovery.request.is_some() => "stop the old copy, and make sure that it is off".to_owned(),
        Step::Fencing => format!("cut the power of {}, and make sure that it is off", or(&recovery.from, "its worker")),
        Step::Choosing => "pick the newest snapshot, and a healthy worker".to_owned(),
        Step::Retiring => "copy its disk, and remove the old record".to_owned(),
        Step::Restoring => format!("start {name} on {}", or(&recovery.to, "a healthy worker")),
        Step::Rerouting => format!("send its traffic to {}", or(&recovery.to, "the new copy")),
        Step::Done => format!("{name} answers"),
    }
}

pub fn age(age: Duration) -> String {
    match age.as_secs() {
        s @ ..60 => format!("{s} s"),
        s @ ..3600 => format!("{} min", s / 60),
        s @ ..172_800 => format!("{} h", s / 3600),
        s => format!("{} days", s / 86_400),
    }
}

/// Zero when the clocks of virtax and of this computer disagree.
fn between(from: Timestamp, to: Timestamp) -> Duration {
    Duration::try_from(to.duration_since(from)).unwrap_or_default()
}

/// Breaks the text into lines. A command between backticks stays whole, so that it can be copied.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for line in text.lines() {
        // A short line may have been laid out with spaces, like the part of the settings file that an error shows.
        if line.chars().count() <= width {
            lines.push(line.to_owned());
            continue;
        }
        let paired = line.matches('`').count() % 2 == 0;
        let (mut pieces, mut in_command) = (Vec::<String>::new(), false);
        for word in line.split_whitespace() {
            match pieces.last_mut().filter(|_| in_command) {
                Some(command) => *command += &format!(" {word}"),
                None => pieces.push(word.to_owned()),
            }
            in_command ^= paired && word.matches('`').count() % 2 == 1;
        }
        let mut now = String::new();
        for piece in pieces {
            if !now.is_empty() && now.chars().count() + 1 + piece.chars().count() > width {
                lines.push(std::mem::take(&mut now));
            }
            if !now.is_empty() {
                now.push(' ');
            }
            now += &piece;
        }
        lines.push(now);
    }
    lines
}

#[derive(Clone, Copy)]
enum Tone {
    Good,
    Wait,
    Bad,
    Quiet,
    Strong,
}

/// Where the text goes.
#[derive(Clone, Copy)]
pub struct Screen {
    pub colour: bool,
}

impl Screen {
    pub fn of(stream: &impl IsTerminal) -> Self {
        let set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        let dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
        Self { colour: stream.is_terminal() && !set("NO_COLOR") && !dumb }
    }

    fn paint(self, tone: Tone, text: &str) -> String {
        let code = match tone {
            Tone::Good => "32",
            Tone::Wait => "33",
            Tone::Bad => "1;31",
            Tone::Quiet => "2",
            Tone::Strong => "1",
        };
        if self.colour && !text.trim().is_empty() { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_owned() }
    }

    /// A label, and the text beside it.
    fn labelled(self, label: &str, text: &str) -> String {
        const INDENT: usize = 8;
        let mut out = String::new();
        for (n, line) in wrap(text, WIDTH - INDENT).iter().enumerate() {
            let label = if n == 0 { label } else { "" };
            let gap = " ".repeat(INDENT - 2 - label.len());
            let _ = writeln!(out, "  {}{gap}{line}", self.paint(Tone::Strong, label));
        }
        out
    }

    pub fn trouble(self, trouble: &Trouble) -> String {
        let mut out = String::new();
        for line in wrap(&trouble.what, WIDTH) {
            let _ = writeln!(out, "{}", self.paint(Tone::Bad, &line));
        }
        if let Some(why) = &trouble.why {
            out += &self.labelled("Why:", why);
        }
        out + &self.labelled("Next:", &trouble.next)
    }

    /// One step of a restore by hand, as it starts.
    pub fn step(self, recovery: &Recovery, step: usize) -> String {
        let (first, this) = (&recovery.steps[0], &recovery.steps[step]);
        let after = between(first.at, this.at).as_secs_f64();
        format!("{after:>5.1} s  {:<9}  {}", this.step.name(), doing(this.step, recovery))
    }

    pub fn restored(self, done: &Recovery) -> String {
        let (name, or) = (&done.machine, |value: &Option<String>| value.clone().unwrap_or_default());
        let head = format!("{name} is back on {}, with its memory.", or(&done.to));
        let took = done.steps.first().zip(done.steps.last()).map(|(a, b)| between(a.at, b.at));
        let detail = format!(
            "That took {:.1} s. {name} goes on from snapshot {}, without what it did after that.",
            took.unwrap_or_default().as_secs_f64(),
            or(&done.point)
        );
        format!("{}\n{}\n", self.paint(Tone::Good, &head), wrap(&detail, WIDTH).join("\n"))
    }

    /// The whole of `resurgo status`. `every` is how often snapshots should come.
    pub fn status(self, status: &Status, every: Duration, now: Timestamp) -> String {
        if status.machines.is_empty() {
            let next = format!(
                "put this label on a machine, and its first snapshot shows within 10 seconds: \
                 `vx machine update mch_... --label {PROTECT}=true`"
            );
            return format!("Nothing is protected yet.\n{}", self.labelled("Next:", &next));
        }
        let views: Vec<_> = status.machines.iter().map(|machine| View::of(machine, status, every, now)).collect();
        let mut out = self.table(&views);
        if let Some(problem) = &status.no_replies {
            out += "\n";
            let what = Trouble::new("Strict mode holds back every reply", &problem.advice);
            out += &self.trouble(&Trouble { why: Some(problem.reason.clone()), ..what });
        }
        // The worst comes first.
        let mut troubled: Vec<_> = views.iter().filter(|view| view.kind != Kind::Good).collect();
        troubled.sort_by_key(|view| view.kind);
        for view in troubled {
            out += "\n";
            out += &self.details(view, every);
        }
        for machine in &status.machines {
            let Some(problem) = &machine.no_room else { continue };
            let worker = machine.worker.as_deref().unwrap_or("its worker");
            let _ = writeln!(
                out,
                "\n{}",
                self.paint(Tone::Wait, &format!("{} would not come back if {worker} died", machine.name))
            );
            out += &self.labelled("Why:", &problem.reason);
            out += &self.labelled("Next:", &problem.advice);
        }
        let back: String = views.iter().filter_map(|view| view.came_back(now)).collect();
        if !back.is_empty() {
            out += "\n";
            out += &back;
        }
        out
    }

    fn table(self, views: &[View]) -> String {
        let cells = views.iter().map(|view| {
            let MachineStatus { name, worker, state, newest, .. } = view.machine;
            let late = if view.kind == Kind::Late { ", late" } else { "" };
            let snapshot = view.age.map_or("none".to_owned(), |old| format!("{} ago{late}", age(old)));
            let point = newest.as_ref().map_or(String::new(), |point| point.id.clone());
            [name.clone(), worker.clone().unwrap_or("-".into()), state.name().to_owned(), snapshot, point]
        });
        let head = ["MACHINE", "WORKER", "STATE", "LAST SNAPSHOT", ""].map(str::to_owned);
        let rows: Vec<_> = std::iter::once(head).chain(cells).collect();
        let widths: [usize; 5] =
            std::array::from_fn(|column| rows.iter().map(|row| row[column].chars().count()).max().unwrap_or(0));
        // The id is only needed to go back to an older snapshot, so it is the first to go when room is short.
        let columns = if widths.iter().sum::<usize>() + 2 * 4 > WIDTH { 4 } else { 5 };
        let mut out = String::new();
        for (n, row) in rows.iter().enumerate() {
            let mut line = String::new();
            for column in 0..columns {
                let text = format!("{:<width$}", row[column], width = widths[column]);
                line += &match column {
                    _ if n == 0 => self.paint(Tone::Quiet, &text),
                    2 => self.paint(views[n - 1].kind.tone(), &text),
                    4 => self.paint(Tone::Quiet, &text),
                    _ => text,
                };
                line += "  ";
            }
            let _ = writeln!(out, "{}", line.trim_end());
        }
        out
    }

    /// What is wrong with one machine, and what to do. Nothing when all is well.
    fn details(self, view: &View, every: Duration) -> String {
        let name = &view.machine.name;
        let head = |tone, text: &str| format!("{}\n", self.paint(tone, text));
        match view.kind {
            Kind::Good => String::new(),
            Kind::Failed => {
                let Some(problem) = &view.machine.problem else { return String::new() };
                let what = view.last.map_or_else(|| format!("{name} was not restored"), title);
                self.trouble(&Trouble { why: reason(&problem.reason), ..Trouble::new(what, &problem.advice) })
            }
            Kind::Shared => {
                let Some(problem) = &view.machine.problem else { return String::new() };
                head(Tone::Bad, &format!("{name} is not protected"))
                    + &self.labelled("Why:", &problem.reason)
                    + &self.labelled("Next:", &problem.advice)
            }
            Kind::Recovering => {
                let Some(last) = view.last else { return String::new() };
                let so_far = last.steps.first().map_or(Duration::ZERO, |first| between(first.at, view.now));
                let since = match (&last.request, &last.from) {
                    (None, Some(from)) => format!("since virtax gave up on {from}"),
                    _ => "since it was asked for".to_owned(),
                };
                head(Tone::Wait, &format!("{name} is being brought back"))
                    + &self.labelled("Now:", &format!("{}: {}", last.step().name(), doing(last.step(), last)))
                    + &self.labelled("Time:", &format!("{} {since}", age(so_far)))
                    + &self.labelled("Next:", "nothing, as long as `resurgo run` is running. It does this by itself")
            }
            Kind::Late => {
                let often = if every.is_zero() {
                    "one after another".to_owned()
                } else {
                    format!("every {} s", every.as_secs_f64())
                };
                let old = age(view.age.unwrap_or_default());
                head(Tone::Wait, &format!("{name} gets no new snapshots"))
                    + &self.labelled("Why:", &format!("the last one is {old} old, and they should come {often}"))
                    + &self
                        .labelled("Next:", "check that `resurgo run` is running. If it is, its log says what is wrong")
            }
            Kind::Waiting => {
                head(Tone::Wait, &format!("{name} has no snapshot yet"))
                    + &self.labelled(
                        "Next:",
                        "wait 10 seconds. If there still is none, check that `resurgo run` is running, and its log",
                    )
            }
            Kind::Off => {
                head(Tone::Wait, &format!("{name} does not run"))
                    + &self.labelled("Why:", "someone stopped or paused it, or its program ended")
                    + &self.labelled(
                        "Next:",
                        "start it again if you need it. Resurgo does not, and takes no snapshots until it runs",
                    )
            }
        }
    }
}

/// What a machine's state means to the reader, worst first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Failed,
    /// Not protected, because another protected machine has its name.
    Shared,
    Recovering,
    /// Protected, but the newest snapshot is old.
    Late,
    /// No snapshot was ever ready.
    Waiting,
    /// Nobody snapshots it, because it does not run.
    Off,
    Good,
}

impl Kind {
    fn tone(self) -> Tone {
        match self {
            Self::Good => Tone::Good,
            Self::Failed | Self::Shared => Tone::Bad,
            _ => Tone::Wait,
        }
    }
}

struct View<'a> {
    machine: &'a MachineStatus,
    kind: Kind,
    /// Of the newest snapshot.
    age: Option<Duration>,
    /// The machine's newest recovery that was not refused.
    last: Option<&'a Recovery>,
    now: Timestamp,
}

impl<'a> View<'a> {
    fn of(machine: &'a MachineStatus, status: &'a Status, every: Duration, now: Timestamp) -> Self {
        let last = status.recoveries.iter().rfind(|one| one.machine == machine.name && !one.refused);
        let made = machine.newest.as_ref().and_then(|point| Timestamp::try_from(point.made).ok());
        // One that has just come back gets the usual time to take its first new snapshot.
        let back = last.and_then(|last| last.steps.last()).map(|step| step.at);
        let quiet = made.map(|made| between(made.max(back.unwrap_or(made)), now));
        let kind = match machine.state {
            State::Recovering => Kind::Recovering,
            State::Failed => Kind::Failed,
            State::Protected if quiet.is_some_and(|quiet| quiet > every + LATE) => Kind::Late,
            State::Protected => Kind::Good,
            State::Unprotected if machine.problem.is_some() => Kind::Shared,
            // One that was paused is still on its worker.
            State::Unprotected if machine.worker.is_none() || made.is_some() => Kind::Off,
            State::Unprotected => Kind::Waiting,
        };
        Self { machine, kind, age: made.map(|made| between(made, now)), last, now }
    }

    /// A line on the last recovery, if it worked.
    fn came_back(&self, now: Timestamp) -> Option<String> {
        let last = self.last.filter(|last| last.result == Outcome::Done)?;
        let (first, end) = (last.steps.first()?.at, last.steps.last()?.at);
        let ago = Some(between(end, now)).filter(|ago| *ago < RECENT)?;
        let took = between(first, end).as_secs_f64();
        let (name, to) = (&last.machine, last.to.as_deref()?);
        let how = match (&last.request, &last.from) {
            (None, Some(from)) => format!("came back on {to}, {took:.1} s after virtax gave up on {from}"),
            _ => format!("was restored by hand on {to}, in {took:.1} s"),
        };
        Some(wrap(&format!("{} ago: {name} {how}.", age(ago)), WIDTH).join("\n") + "\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cluster::{Point, PointState};
    use crate::journal::StepAt;
    use crate::status::Problem;

    const PLAIN: Screen = Screen { colour: false };
    const EVERY: Duration = Duration::from_secs(5);

    fn now() -> Timestamp {
        "2026-12-27T12:00:00Z".parse().unwrap()
    }

    fn ago(seconds: f64) -> Timestamp {
        now() - Duration::from_secs_f64(seconds)
    }

    /// A recovery of `shop` from worker-1 to worker-0. Its steps started this many seconds ago.
    fn recovery(result: Outcome, steps: &[(Step, f64)]) -> Recovery {
        let saved = r#"{"id": "rec_1", "machine": "shop", "from": "worker-1", "to": "worker-0", "result": "done",
            "point": "pnt_133cd99af4f2ea9add2b", "reason": null, "steps": [], "request": null, "only_point": null,
            "old": {"id": "mch_1", "name": "shop", "labels": {}, "tags": [], "worker": "worker-1", "phase": "Running",
            "nets": [], "memory": 536870912, "called_off": null}, "ports": [], "tried": [], "new_machine": null,
            "may_retry": false}"#;
        let steps = steps.iter().map(|&(step, at)| StepAt { step, at: ago(at) }).collect();
        Recovery { result, steps, ..serde_json::from_str(saved).unwrap() }
    }

    fn machine(name: &str, worker: Option<&str>, state: State, snapshot: Option<f64>) -> MachineStatus {
        let newest = snapshot.map(|seconds| Point {
            id: "pnt_9216323d979ab255d466".to_owned(),
            machine: name.to_owned(),
            of: "mch_1".to_owned(),
            snapshot: None,
            made: std::time::SystemTime::UNIX_EPOCH + between(Timestamp::UNIX_EPOCH, ago(seconds)),
            state: PointState::Ready,
            disks: Vec::new(),
            memory: 0,
        });
        MachineStatus {
            name: name.to_owned(),
            worker: worker.map(Into::into),
            state,
            newest,
            problem: None,
            no_room: None,
        }
    }

    fn failed(name: &str, worker: Option<&str>, last: &Recovery) -> MachineStatus {
        let problem = Problem { reason: last.reason.clone().unwrap_or_default(), advice: last.advice() };
        MachineStatus { problem: Some(problem), ..machine(name, worker, State::Failed, Some(47.0)) }
    }

    fn shown(machines: Vec<MachineStatus>, recoveries: Vec<Recovery>) -> String {
        PLAIN.status(&Status { machines, no_replies: None, recoveries }, EVERY, now())
    }

    fn on(name: &str, worker: &str, snapshot: f64) -> MachineStatus {
        machine(name, Some(worker), State::Protected, Some(snapshot))
    }

    fn not_fenced() -> Recovery {
        let why = "cannot confirm that worker-1 is off, so nothing was restored: `echo cannot; exit 1` failed (exit \
                   status: 1): ";
        let failed = recovery(Outcome::Failed, &[(Step::Suspected, 90.0), (Step::Fencing, 88.0)]);
        Recovery { reason: Some(why.to_owned()), point: None, to: None, ..failed }
    }

    /// Everything that was ever saved in `results/`.
    fn saved() -> Vec<Recovery> {
        let mut all = Vec::new();
        let mut folders = vec![Path::new(env!("CARGO_MANIFEST_DIR")).join("../../results")];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy();
                if path.is_dir() {
                    folders.push(path);
                } else if name.starts_with("rec_") && name.ends_with(".json") {
                    all.push(serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap());
                }
            }
        }
        all
    }

    #[test]
    fn with_nothing_protected_it_says_how_to_start() {
        let expected = "\
Nothing is protected yet.
  Next: put this label on a machine, and its first snapshot shows within 10
        seconds: `vx machine update mch_... --label resurgo/protect=true`
";
        assert_eq!(shown(vec![], vec![]), expected);
    }

    #[test]
    fn when_all_is_well_it_is_short_and_names_the_last_recovery() {
        let done = recovery(Outcome::Done, &[(Step::Suspected, 138.5), (Step::Fencing, 136.0), (Step::Done, 120.0)]);
        let expected = "\
MACHINE  WORKER    STATE      LAST SNAPSHOT
cart     worker-0  protected  2 s ago        pnt_9216323d979ab255d466
shop     worker-0  protected  3 s ago        pnt_9216323d979ab255d466

2 min ago: shop came back on worker-0, 18.5 s after virtax gave up on worker-1.
";
        assert_eq!(shown(vec![on("cart", "worker-0", 2.0), on("shop", "worker-0", 3.0)], vec![done]), expected);

        let by_hand = recovery(Outcome::Done, &[(Step::Fencing, 7235.2), (Step::Done, 7200.0)]);
        let by_hand = Recovery { request: Some("1".to_owned()), ..by_hand };
        let last_line = "\n2 h ago: shop was restored by hand on worker-0, in 35.2 s.\n";
        assert!(shown(vec![on("shop", "worker-0", 3.0)], vec![by_hand]).ends_with(last_line));
        let long_ago = recovery(Outcome::Done, &[(Step::Suspected, 90_000.0), (Step::Done, 89_990.0)]);
        assert!(!shown(vec![on("shop", "worker-0", 3.0)], vec![long_ago]).contains("came back"));
    }

    #[test]
    fn each_machine_with_a_problem_says_what_to_do_and_the_worst_comes_first() {
        let why = "cart started again on worker-0 without its memory. Its last good snapshot, \
                   pnt_acb5676a2833fc09db6f, is kept, and no new ones are taken";
        let lost = recovery(Outcome::Failed, &[(Step::Suspected, 97.0)]);
        let lost = Recovery { machine: "cart".to_owned(), restarted: true, reason: Some(why.to_owned()), ..lost };
        let machines = vec![
            failed("cart", Some("worker-0"), &lost),
            machine("db", Some("worker-0"), State::Unprotected, None),
            machine("mail", None, State::Unprotected, Some(4000.0)),
            failed("shop", Some("worker-1"), &not_fenced()),
        ];
        let expected = "\
MACHINE  WORKER    STATE        LAST SNAPSHOT
cart     worker-0  failed       47 s ago       pnt_9216323d979ab255d466
db       worker-0  unprotected  none
mail     -         unprotected  1 h ago        pnt_9216323d979ab255d466
shop     worker-1  failed       47 s ago       pnt_9216323d979ab255d466

cart restarted and lost its memory
  Why:  cart started again on worker-0 without its memory. Its last good
        snapshot, pnt_acb5676a2833fc09db6f, is kept, and no new ones are taken
  Next: run `resurgo restore cart` to go back to that snapshot, without what
        cart did since. To go on without the old memory, take the label
        resurgo/protect off, and put it back 5 seconds later

shop was not restored
  Why:  cannot confirm that worker-1 is off, so nothing was restored:
        `echo cannot; exit 1` failed (exit status: 1)
  Next: fix the power control of worker-1, then run `resurgo restore shop`

db has no snapshot yet
  Next: wait 10 seconds. If there still is none, check that `resurgo run` is
        running, and its log

mail does not run
  Why:  someone stopped or paused it, or its program ended
  Next: start it again if you need it. Resurgo does not, and takes no snapshots
        until it runs
";
        assert_eq!(shown(machines, vec![lost, not_fenced()]), expected);
    }

    #[test]
    fn a_recovery_under_way_says_how_far_it_is() {
        use Step::*;
        let steps = [(Suspected, 14.2), (Fencing, 12.0), (Choosing, 5.0), (Retiring, 4.0), (Restoring, 1.0)];
        let going = recovery(Outcome::Running, &steps);
        let expected = "\
MACHINE  WORKER  STATE       LAST SNAPSHOT
shop     -       recovering  19 s ago       pnt_9216323d979ab255d466

shop is being brought back
  Now:  restoring: start shop on worker-0
  Time: 14 s since virtax gave up on worker-1
  Next: nothing, as long as `resurgo run` is running. It does this by itself
";
        assert_eq!(shown(vec![machine("shop", None, State::Recovering, Some(19.0))], vec![going]), expected);
    }

    /// Without Lifeline, a machine stays "protected" while its last snapshot gets older and older.
    #[test]
    fn an_old_snapshot_is_called_late() {
        let expected = "\
MACHINE  WORKER    STATE      LAST SNAPSHOT
shop     worker-1  protected  5 min ago, late  pnt_9216323d979ab255d466

shop gets no new snapshots
  Why:  the last one is 5 min old, and they should come every 5 s
  Next: check that `resurgo run` is running. If it is, its log says what is
        wrong
";
        let said = shown(vec![on("shop", "worker-1", 300.0)], vec![]);
        assert_eq!(said, expected);
        assert!(shown(vec![on("shop", "worker-1", 36.0)], vec![]).contains("late"));
        assert!(!shown(vec![on("shop", "worker-1", 34.0)], vec![]).contains("late"));
        let just_back = recovery(Outcome::Done, &[(Step::Suspected, 60.0), (Step::Done, 3.0)]);
        assert!(!shown(vec![on("shop", "worker-0", 66.0)], vec![just_back]).contains("late"), "it has just come back");
    }

    #[test]
    fn a_shared_name_and_a_lack_of_room_say_what_to_do() {
        let problem = |reason: &str, advice: &str| Some(Problem { reason: reason.into(), advice: advice.into() });
        let shared = MachineStatus {
            problem: problem("2 protected machines have this name", "rename all but one"),
            ..machine("cart", None, State::Unprotected, Some(9.0))
        };
        let shop =
            MachineStatus { no_room: problem("it needs 512 MiB", "add a worker"), ..on("shop", "worker-1", 3.0) };
        let expected = "\
MACHINE  WORKER    STATE        LAST SNAPSHOT
cart     -         unprotected  9 s ago        pnt_9216323d979ab255d466
shop     worker-1  protected    3 s ago        pnt_9216323d979ab255d466

cart is not protected
  Why:  2 protected machines have this name
  Next: rename all but one

shop would not come back if worker-1 died
  Why:  it needs 512 MiB
  Next: add a worker
";
        assert_eq!(shown(vec![shared, shop], vec![]), expected);
    }

    /// It is about every client, so it comes before what is wrong with one machine, and only once.
    #[test]
    fn strict_mode_that_releases_nothing_is_said_once_and_first() {
        let why = "strict mode covers one protected machine, and there are 2 (cart, shop), so no client gets a reply";
        let problem = Problem { reason: why.into(), advice: "take the label resurgo/protect off all but one".into() };
        let with = |one| MachineStatus { problem: Some(problem.clone()), ..one };
        let status = Status {
            machines: vec![with(on("cart", "worker-0", 2.0)), with(on("shop", "worker-1", 300.0))],
            no_replies: Some(problem.clone()),
            recoveries: vec![],
        };
        let expected = "\
MACHINE  WORKER    STATE      LAST SNAPSHOT
cart     worker-0  protected  2 s ago          pnt_9216323d979ab255d466
shop     worker-1  protected  5 min ago, late  pnt_9216323d979ab255d466

Strict mode holds back every reply
  Why:  strict mode covers one protected machine, and there are 2 (cart, shop),
        so no client gets a reply
  Next: take the label resurgo/protect off all but one

shop gets no new snapshots
";
        let said = PLAIN.status(&status, EVERY, now());
        assert!(said.starts_with(expected), "{said}");
    }

    #[test]
    fn colour_only_repeats_what_the_words_say() {
        let status = Status {
            machines: vec![on("cart", "worker-0", 2.0), failed("shop", Some("worker-1"), &not_fenced())],
            no_replies: None,
            recoveries: vec![not_fenced()],
        };
        let coloured = Screen { colour: true }.status(&status, EVERY, now());
        let mut plain = String::new();
        for (n, part) in coloured.split("\x1b[").enumerate() {
            plain += if n == 0 { part } else { part.split_once('m').unwrap().1 };
        }
        assert!(coloured.contains("\x1b["));
        assert_eq!(plain, PLAIN.status(&status, EVERY, now()));
    }

    #[test]
    fn a_long_name_pushes_out_the_snapshots_id_and_nothing_else() {
        let said = shown(vec![on("a-machine-with-a-rather-long-name", "worker-0", 4.0)], vec![]);
        assert!(said.ends_with("a-machine-with-a-rather-long-name  worker-0  protected  4 s ago\n"), "{said}");
    }

    #[test]
    fn commands_are_never_broken() {
        let text = "one two three `resurgo restore shop` four five six seven";
        assert_eq!(wrap(text, 20), ["one two three", "`resurgo restore shop`", "four five six seven"]);
        assert_eq!(wrap("a lone ` does not stop it", 12), ["a lone `", "does not", "stop it"]);
        assert_eq!(wrap("6 | strickt    = false\n  | ^^^", 30), ["6 | strickt    = false", "  | ^^^"]);
    }

    #[test]
    fn everything_ever_saved_fits_and_says_what_to_do() {
        let all = saved();
        assert!(all.len() > 100, "{}", all.len());
        for one in all {
            let mut said = String::new();
            if one.result == Outcome::Failed {
                let trouble = PLAIN.trouble(&Trouble::restoring(&one));
                assert!(trouble.contains("\n  Next: "), "{trouble}");
                said += &trouble;
            }
            if one.blocks() {
                said += &shown(vec![failed(&one.machine, None, &one)], vec![one.clone()]);
            }
            if one.result == Outcome::Done {
                said += &PLAIN.restored(&one);
            }
            for step in 0..one.steps.len() {
                said += &(PLAIN.step(&one, step) + "\n");
            }
            for line in said.lines() {
                assert!(line.chars().count() <= WIDTH, "{}: {line}", one.id);
            }
        }
    }

    #[test]
    fn a_machine_that_runs_but_does_not_answer_is_not_called_lost() {
        let why = "the machine runs, but port 8081 does not answer: nothing listens there";
        let silent = recovery(Outcome::Failed, &[(Step::Suspected, 90.0), (Step::Rerouting, 60.0)]);
        let silent = Recovery { reason: Some(why.to_owned()), ..silent };
        let expected = "
shop was restored, but does not answer
  Why:  the machine runs, but port 8081 does not answer: nothing listens there
  Next: check shop itself, or run `resurgo restore shop` to start it from its
        snapshot again
";
        let said = shown(vec![failed("shop", Some("worker-0"), &silent)], vec![silent.clone()]);
        assert!(said.ends_with(expected), "{said}");
        let no_room = Recovery { steps: vec![StepAt { step: Step::Choosing, at: now() }], ..silent };
        assert!(no_room.advice().starts_with("bring a worker back or free some room"), "{}", no_room.advice());
    }

    #[test]
    fn a_machine_that_does_not_run_is_not_waiting_for_a_snapshot() {
        let off = |worker, snapshot| shown(vec![machine("shop", worker, State::Unprotected, snapshot)], vec![]);
        assert!(off(Some("worker-0"), Some(90.0)).contains("\nshop does not run\n"), "paused, still on its worker");
        assert!(off(None, None).contains("\nshop does not run\n"), "stopped before its first snapshot");
        assert!(off(Some("worker-0"), None).contains("\nshop has no snapshot yet\n"));
    }

    #[test]
    fn a_refused_restore_does_not_hide_the_recovery_before_it() {
        let done = recovery(Outcome::Done, &[(Step::Suspected, 138.5), (Step::Done, 120.0)]);
        let refused = recovery(Outcome::Failed, &[(Step::Fencing, 60.0)]);
        let refused = Recovery { refused: true, may_retry: true, ..refused };
        assert!(shown(vec![on("shop", "worker-0", 3.0)], vec![done, refused]).contains("\n2 min ago: shop came back"));
    }

    #[test]
    fn a_refused_restore_says_what_would_work() {
        let refused = |change: fn(&mut Recovery)| {
            let mut one = recovery(Outcome::Failed, &[(Step::Fencing, 1.0)]);
            (one.request, one.refused, one.may_retry, one.point) = (Some("1".to_owned()), true, true, None);
            change(&mut one);
            let said = PLAIN.trouble(&Trouble::restoring(&one));
            assert!(said.starts_with("shop was not restored, and nothing was changed\n"), "{said}");
            said.split_once("Next: ").unwrap().1.replace("\n        ", " ")
        };
        assert_eq!(refused(|one| one.old.id.clear()), "check the name, then try again\n");
        assert_eq!(
            refused(|one| one.only_point = Some("pnt_typo".to_owned())),
            "leave `--point` out to use the newest snapshot\n"
        );
        assert_eq!(
            refused(|one| one.point = Some("pnt_1".to_owned())),
            "bring a worker back or free some room on one, then run `resurgo restore shop` again\n"
        );
        assert_eq!(
            refused(|_| {}),
            "wait until `resurgo status` shows a new snapshot of shop, then run `resurgo restore shop` again\n"
        );
        // Protection goes on after this one, but whoever asked still has no restored machine.
        let tried = Recovery { may_retry: true, request: Some("1".to_owned()), ..not_fenced() };
        assert!(PLAIN.trouble(&Trouble::restoring(&tried)).contains("Next: fix the power control of worker-1"));
    }

    #[test]
    fn trouble_with_the_state_directory_says_how_to_solve_it() {
        let next = |error: anyhow::Error| {
            let said = PLAIN.trouble(&Trouble::with_state(&error.context("cannot read it"), Path::new("/var/x")));
            assert!(said.starts_with("cannot read it\n  Why:  "), "{said}");
            said.split_once("Next: ").unwrap().1.to_owned()
        };
        let io = |kind| anyhow::Error::from(std::io::Error::from(kind));
        assert_eq!(
            next(io(std::io::ErrorKind::PermissionDenied)),
            "make /var/x yours: `sudo mkdir -p /var/x`, then\n        `sudo chown \"$USER\" /var/x`\n"
        );
        assert!(next(io(std::io::ErrorKind::StorageFull)).contains("its disk is not full"));
        assert!(next(serde_json::from_str::<u8>("{").unwrap_err().into()).starts_with("move that file"));
    }
}
