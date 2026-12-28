//! Writes straight to the machine's own address, past virtax's public one. Only the cluster's servers can reach it, so
//! ctl-0 does it. This is how Quorum looks for an old copy that still takes writes.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Result, bail};
use serde::Deserialize;
use serde_json::json;

use super::command::{self, Said};
use super::servers::Servers;
use crate::history::{Answer, Call};
use crate::stored;
use crate::time::now_ns;

/// `curl` gives up after 3 seconds, so this is only for a connection to ctl-0 that hangs.
const LIMIT: Duration = Duration::from_secs(10);

impl Servers {
    /// Sends one write, with the same kind of value as the load clients send.
    ///
    /// An error means that it can't be said whether anything was sent at all. Then try again with the same `seq`: the
    /// service ignores a repeat. Don't save it as a call, because the judge would take it for a try.
    pub async fn write(&self, machine: SocketAddr, client: &str, seq: u64, value_bytes: usize) -> Result<Call> {
        let line = format!(
            "curl -sS -m 3 -w '\\n%{{http_code}}' -H 'content-type: application/json' --data-binary @- http://{machine}/write"
        );
        let body = json!({ "client": client, "seq": seq, "value": stored::sent(client, seq, value_bytes) }).to_string();
        let what = format!("write {seq} of {client} straight to {machine}");
        let command = self.command("ctl-0", &line)?;
        let start_ns = now_ns();
        let said = command::run(&what, command, &body, LIMIT).await?;
        let end_ns = now_ns();
        Ok(Call { client: client.into(), seq, start_ns, end_ns, answer: answer(&what, &said)? })
    }
}

/// What this says about the write, with the same meaning as in the history of the load clients.
fn answer(what: &str, said: &Said) -> Result<Answer> {
    #[derive(Deserialize)]
    struct Written {
        index: u64,
    }
    match said.code {
        Some(0) => {}
        // Nobody took the connection, so nothing was sent.
        Some(7) => return Ok(Answer::Failed),
        // `curl` isn't there, the connection to ctl-0 failed, or a signal ended it.
        Some(126 | 127 | 255) | None => bail!("cannot {what}: {}", said.err),
        Some(_) => return Ok(Answer::Unknown),
    }
    let (body, status) = said.out.rsplit_once('\n').unwrap_or(("", &said.out));
    Ok(match status.as_bytes() {
        b"200" => match serde_json::from_str::<Written>(body) {
            Ok(Written { index }) => Answer::Confirmed { index },
            Err(_) => Answer::Unknown,
        },
        // The service checks a request before it writes anything.
        [b'4', ..] => Answer::Failed,
        _ => Answer::Unknown,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(code: i32, out: &str) -> Option<Answer> {
        answer("write", &Said { code: Some(code), out: out.into(), err: String::new() }).ok()
    }

    #[test]
    fn an_answer_means_the_same_as_in_the_history() {
        assert_eq!(said(0, "{\"index\":7}\n200"), Some(Answer::Confirmed { index: 7 }));
        assert_eq!(said(0, "client must not be empty\n422"), Some(Answer::Failed));
        assert_eq!(said(0, "the disk failed\n500"), Some(Answer::Unknown));
        assert_eq!(said(0, "hello\n200"), Some(Answer::Unknown));
        assert_eq!(said(0, ""), Some(Answer::Unknown));
        assert_eq!(said(7, "000"), Some(Answer::Failed), "nobody took the connection");
        assert_eq!(said(28, "000"), Some(Answer::Unknown), "no answer in time");
        assert_eq!(said(52, "000"), Some(Answer::Unknown), "closed without an answer");
    }

    #[test]
    fn a_write_that_was_perhaps_never_tried_is_no_answer() {
        assert_eq!(said(255, ""), None, "ssh failed");
        assert_eq!(said(127, ""), None, "no curl");
        assert!(answer("write", &Said { code: None, out: String::new(), err: String::new() }).is_err());
    }
}
