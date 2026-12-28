//! Programs that hang, fail, or leave something behind.

use std::fs;
use std::time::{Duration, Instant};

use resurgo_quorum::lab::command::{good, run};
use tokio::process::Command;
use tokio::time::sleep;

use crate::stand_in::runs;

const PLENTY: Duration = Duration::from_secs(20);

fn shell(line: &str) -> Command {
    let mut command = Command::new("bash");
    command.args(["-c", line]);
    command
}

#[tokio::test]
async fn a_program_that_hangs_is_ended_with_all_it_started() {
    let folder = tempfile::tempdir().unwrap();
    let child = folder.path().join("child");
    let line = format!("sleep 60 & echo $! > {}; wait", child.display());
    let begun = Instant::now();
    let said = run("wait for ever", shell(&line), "", Duration::from_millis(500)).await.unwrap_err().to_string();
    assert_eq!(said, "`wait for ever` did not finish in 0.5 s");
    let child = fs::read_to_string(child).unwrap();
    while runs(&child) {
        assert!(begun.elapsed() < Duration::from_secs(10), "what it started still runs");
        sleep(Duration::from_millis(10)).await;
    }
}

/// Such as what `sudo` started: we may not end it, and it holds the output open.
#[tokio::test]
async fn a_child_that_cannot_be_ended_holds_nobody_up() {
    let begun = Instant::now();
    run("lose a child", shell("setsid sleep 5 & wait"), "", Duration::from_millis(300)).await.unwrap_err();
    assert!(begun.elapsed() < Duration::from_secs(3), "it took {:?}", begun.elapsed());
}

/// `power on` starts a server that has to go on when the script is done.
#[tokio::test]
async fn a_server_that_was_started_goes_on() {
    let line = "setsid sleep 60 > /dev/null 2>&1 < /dev/null & echo $!";
    let server = good("start a server", shell(line), "", PLENTY).await.unwrap();
    assert!(runs(&server));
    good("stop it", shell(&format!("kill {server}")), "", PLENTY).await.unwrap();
}

#[tokio::test]
async fn a_failure_says_what_and_why() {
    let failed = good("do it", shell("echo half; echo the reason >&2; exit 3"), "", PLENTY).await;
    assert_eq!(failed.unwrap_err().to_string(), "`do it` failed with code 3: the reason");
    let failed = good("do it", shell("echo only this; exit 1"), "", PLENTY).await;
    assert_eq!(failed.unwrap_err().to_string(), "`do it` failed with code 1: only this");
    let ended = good("do it", shell("kill -9 $$"), "", PLENTY).await;
    assert_eq!(ended.unwrap_err().to_string(), "`do it` was ended by a signal: ");
    let missing = run("do it", Command::new("/not/there"), "", PLENTY).await;
    assert_eq!(missing.unwrap_err().to_string(), "cannot start `do it`");
}

/// More than fits between two programs at once, so we have to read while we write. Some versions of `cat` make room for
/// 1 MiB, so it has to be a lot more than that.
#[tokio::test]
async fn a_long_input_and_output_get_through() {
    let long = "x".repeat(8_000_000);
    assert_eq!(good("repeat it", shell("cat"), &long, PLENTY).await.unwrap(), long);
    // And a program that doesn't read it is no failure.
    assert_eq!(good("ignore it", shell("echo done"), &long, PLENTY).await.unwrap(), "done");
}
