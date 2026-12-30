//! Lifeline: it snapshots protected virtax machines, and brings them back on another worker when theirs dies.
//!
//! The `resurgo` program is built on this library. Others should only need [`status`], which says what `resurgo status`
//! says and changes nothing, with [`config`] and [`virtax_cluster`].

pub mod cluster;
pub mod config;
pub mod detect;
pub mod engine;
#[cfg(test)]
mod fake;
pub mod journal;
pub mod power;
pub mod proxy;
pub mod recover;
pub mod room;
pub mod show;
pub mod snapshots;
pub mod status;
#[cfg(test)]
mod tests;
pub mod virtax_cluster;
pub mod watch;
