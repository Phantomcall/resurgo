//! What `quorum demo` shows while it goes on.

use std::process::Command;

use resurgo_quorum::judge::Outcome::Pass;

use crate::cluster::{Cluster, Flaw};
use crate::judged::outcomes;

const INSIDE: &str = "QUORUM_TEST_DEMO";

/// The numbers in one of its lines: the seconds from the fault on, and how many writes were confirmed.
fn numbers(line: &str) -> Option<(i64, u64)> {
    let words: Vec<_> = line.split_whitespace().collect();
    let [_time, second, "s", confirmed, "writes", "confirmed", "service:", ..] = words[..] else { return None };
    Some((second.parse().unwrap(), confirmed.parse().unwrap()))
}

/// It is shown on the terminal, so the test starts itself again and reads what comes out.
#[test]
fn a_demo_shows_each_second() {
    if std::env::var_os(INSIDE).is_some() {
        let mut cluster = Cluster::new(Flaw::None);
        (cluster.plan, cluster.quorum.live) = (Cluster::strict_plan(), true);
        // So that it can be seen for a while that the service is back.
        cluster.quorum.limits.settle = std::time::Duration::from_secs(3);
        let judged = cluster.run().unwrap();
        assert_eq!(outcomes(&judged), [Pass; 5], "{judged:#?}");
        println!("CONFIRMED {}", judged.numbers.writes_confirmed);
        return;
    }
    let mut again = Command::new(std::env::current_exe().unwrap());
    again.args(["--exact", "live::a_demo_shows_each_second", "--nocapture"]).env(INSIDE, "yes");
    let out = again.output().unwrap();
    let screen = String::from_utf8(out.stdout).unwrap();
    assert!(out.status.success(), "{screen}{}", String::from_utf8_lossy(&out.stderr));

    assert!(!screen.contains('\x1b'), "colour, but this is no terminal: {screen}");
    // What comes after it is from the test program itself.
    let (screen, confirmed) = screen.split_once("CONFIRMED ").unwrap();
    let lines: Vec<_> = screen.lines().collect();
    let wide: Vec<_> = lines.iter().filter(|line| line.chars().count() > 80).collect();
    assert!(wide.is_empty(), "{wide:#?}");

    let at =
        |what: &str| lines.iter().position(|line| line.contains(what)).unwrap_or_else(|| panic!("{what}: {screen}"));
    let parts = ["1. Load", "2. Power cut", "worker-0 is off", "3. Recovery", "ANSWERS AGAIN", "4. Check"].map(at);
    assert!(parts.is_sorted(), "{screen}");
    let [_, cut, _, recovery, back, check] = parts;

    // The fault comes after 5 s, and then every second counts from it.
    let shown: Vec<_> = lines.iter().filter_map(|line| numbers(line)).collect();
    let last = shown.last().unwrap().0;
    let expected: Vec<_> = (-5..=last).filter(|second| *second != 0).collect();
    assert_eq!(shown.iter().map(|(second, _)| *second).collect::<Vec<_>>(), expected, "{screen}");
    assert!(last >= 3 && shown.is_sorted_by_key(|(_, confirmed)| *confirmed), "{screen}");
    assert!(lines[..cut].iter().any(|line| line.contains("-1 s") && line.ends_with("service: answers")), "{screen}");
    assert!(lines[recovery..back].iter().any(|line| line.ends_with("service: no answer")), "{screen}");
    assert!(lines[back + 1..check].iter().any(|line| line.ends_with("service: answers")), "{screen}");

    // The last number is nearly what the judge counted: the clients go on until the old worker is back.
    let confirmed: u64 = confirmed.lines().next().unwrap().parse().unwrap();
    let (before, after) = (shown[4].1, shown.last().unwrap().1);
    assert!(0 < before && before < after && after <= confirmed, "{screen}");
}
