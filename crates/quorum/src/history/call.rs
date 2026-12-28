//! One call of a client, and what it was told.

/// One attempt of a client to write. A write that is tried again has several.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub client: String,
    /// The client's own number for the write. Together with the client's name, it says which write this is.
    pub seq: u64,
    /// Nanoseconds since 1970 on the host's clock, as is `end_ns`.
    pub start_ns: u64,
    pub end_ns: u64,
    pub answer: Answer,
}

/// What the client was told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The write is saved, at this place in the service's log.
    Confirmed { index: u64 },
    /// The write certainly did not happen.
    Failed,
    /// It may have happened or not, for example after a timeout. It is no proof of anything, either way.
    Unknown,
}
