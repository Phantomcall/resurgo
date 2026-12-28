//! Measures how far a server's clock is from the host's. Virtax times a snapshot by ctl-0's clock, and everything else
//! in a run is timed by the host's.

use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::time::timeout;

use super::servers::Servers;
use crate::keep::Clock;
use crate::time::now_ns;

const LIMIT: Duration = Duration::from_secs(10);
const TIMES: usize = 40;

/// One question to the server.
#[derive(Clone, Copy, Debug)]
struct Asked {
    sent_ns: u64,
    /// The server's answer.
    there_ns: u64,
    back_ns: u64,
}

impl Servers {
    /// Asks for the time again and again over one connection. The quickest answer says the most.
    pub async fn clock(&self, server: &str) -> Result<Clock> {
        let measured = timeout(LIMIT, self.ask_the_time(server)).await;
        let asked = measured.map_err(anyhow::Error::from).flatten();
        let asked = asked.with_context(|| format!("cannot measure {server}'s clock"))?;
        Ok(difference(&asked).expect("it was asked at least once"))
    }

    async fn ask_the_time(&self, server: &str) -> Result<Vec<Asked>> {
        let mut command = self.command(server, "while read -r _; do date +%s%N; done")?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
        let mut child = command.process_group(0).spawn().context("cannot start ssh")?;
        let mut questions = child.stdin.take().expect("it was asked for");
        let mut answers = BufReader::new(child.stdout.take().expect("it was asked for")).lines();
        let mut asked = Vec::new();
        for _ in 0..TIMES {
            let sent_ns = now_ns();
            questions.write_all(b"\n").await?;
            let answer = answers.next_line().await?.context("the connection was closed")?;
            let back_ns = now_ns();
            let there_ns = answer.trim().parse().with_context(|| format!("{answer:?} is not a time"))?;
            asked.push(Asked { sent_ns, there_ns, back_ns });
        }
        Ok(asked)
    }
}

/// The server looked at its clock at some moment between the question and the answer. The middle is the best guess, and
/// half of that time is the most it can be wrong.
fn difference(asked: &[Asked]) -> Option<Clock> {
    let quickest = asked.iter().min_by_key(|one| one.back_ns.saturating_sub(one.sent_ns))?;
    let took = quickest.back_ns.saturating_sub(quickest.sent_ns);
    let middle = quickest.sent_ns + took / 2;
    Some(Clock { ahead_ns: quickest.there_ns.wrapping_sub(middle).cast_signed(), within_ns: took.div_ceil(2) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quickest_answer_counts() {
        let slow = Asked { sent_ns: 1_000, there_ns: 9_000, back_ns: 2_000 };
        let quick = Asked { sent_ns: 5_000, there_ns: 5_300, back_ns: 5_101 };
        assert_eq!(difference(&[slow, quick, slow]), Some(Clock { ahead_ns: 250, within_ns: 51 }));
        let behind = Asked { sent_ns: 5_000, there_ns: 4_000, back_ns: 5_100 };
        assert_eq!(difference(&[behind]), Some(Clock { ahead_ns: -1_050, within_ns: 50 }));
        assert_eq!(difference(&[]), None);
    }
}
