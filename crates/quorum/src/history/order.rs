//! Checks that no line is missing between two calls of the same client.

use std::collections::HashMap;

use super::call::{Answer, Call};

/// Where every client is in its work. Calls of different clients overlap all the time, so each is followed alone.
#[derive(Default)]
pub(super) struct Order {
    clients: HashMap<String, Due>,
}

impl Order {
    pub(super) fn follow(&mut self, call: &Call) -> Result<(), String> {
        self.clients.entry(call.client.clone()).or_default().follow(call)
    }
}

/// What a client does next. It makes one call at a time, starts with write 1, and goes on to the next write only once
/// the last one is confirmed. So a call that breaks this order shows that lines are missing.
struct Due {
    seq: u64,
    /// When its last call ended.
    after_ns: u64,
}

impl Default for Due {
    fn default() -> Self {
        Self { seq: 1, after_ns: 0 }
    }
}

impl Due {
    fn follow(&mut self, call: &Call) -> Result<(), String> {
        let client = &call.client;
        if call.seq != self.seq {
            return Err(format!(
                "{client} sent write {} when write {} was due, so lines are missing",
                call.seq, self.seq
            ));
        }
        if call.start_ns < self.after_ns {
            return Err(format!("{client} made this call before its last one ended, so the clock was set back"));
        }
        self.after_ns = call.end_ns;
        if matches!(call.answer, Answer::Confirmed { .. }) {
            self.seq += 1;
        }
        Ok(())
    }
}
