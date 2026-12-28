//! The host's clock. Everything in a run is timed by it.

use std::time::{SystemTime, UNIX_EPOCH};

/// Nanoseconds since 1970.
pub fn now_ns() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).expect("the clock is set to a time before 1970");
    since.as_nanos().try_into().expect("the clock is set to a time after 2554")
}
