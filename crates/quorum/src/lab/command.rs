//! Runs other programs. Each one has a time limit, because by themselves `vx` and `ssh` can wait forever.

use std::pin::pin;
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::time::timeout;

/// What a program said, and how it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// `None` if a signal ended it.
    pub code: Option<i32>,
    pub out: String,
    pub err: String,
}

/// Runs the program to its end and gives it `input`. `what` names it in messages.
pub async fn run(what: &str, mut command: Command, input: &str, limit: Duration) -> Result<Said> {
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    // A group of its own, so that all it started can be ended with it, and so that Ctrl-C leaves it alone: Quorum itself
    // decides what still has to be done then.
    command.process_group(0).kill_on_drop(true);
    let mut child = command.spawn().with_context(|| format!("cannot start `{what}`"))?;
    let group = child.id();
    let mut stdin = child.stdin.take().expect("it was asked for");
    let mut work = pin!(async move {
        let give = async move {
            // A program that ends without reading everything is no error by itself.
            let _ = stdin.write_all(input.as_bytes()).await;
            drop(stdin);
        };
        // Both at once: a program whose output nobody reads stops reading its input, and then both would wait forever.
        let ((), ended) = tokio::join!(give, child.wait_with_output());
        ended
    });
    let Ok(ended) = timeout(limit, work.as_mut()).await else {
        if let Some(group) = group {
            // Not waited for: what `sudo` started can't be ended by us, and must not hold us up.
            let _ = signal("KILL", &format!("-{group}")).await;
        }
        bail!("`{what}` did not finish in {} s", limit.as_secs_f32());
    };
    let ended = ended.with_context(|| format!("cannot run `{what}`"))?;
    let text = |bytes: Vec<u8>| String::from_utf8_lossy(&bytes).trim().to_owned();
    Ok(Said { code: ended.status.code(), out: text(ended.stdout), err: text(ended.stderr) })
}

/// What the program printed. Any end but a good one is an error.
pub async fn good(what: &str, command: Command, input: &str, limit: Duration) -> Result<String> {
    let said = run(what, command, input, limit).await?;
    let why = if said.err.is_empty() { &said.out } else { &said.err };
    match said.code {
        Some(0) => Ok(said.out),
        Some(code) => bail!("`{what}` failed with code {code}: {why}"),
        None => bail!("`{what}` was ended by a signal: {why}"),
    }
}

/// Sends a signal, such as "TERM", to a process, or to a group when its number has a minus.
pub(crate) async fn signal(name: &str, to: &str) -> Result<()> {
    let status = Command::new("kill").args(["-s", name, "--", to]).stderr(Stdio::null()).status().await;
    ensure!(status.context("cannot start `kill`")?.success(), "cannot send {name} to {to}");
    Ok(())
}
