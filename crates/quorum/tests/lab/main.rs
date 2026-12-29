//! Tries the parts of Quorum that touch the cluster, on this computer. Small scripts in `bin/` stand in for `vx`,
//! `scripts/power`, `ssh` and Lifeline. The demo service, the load clients and `curl` are the real ones.

mod command;
mod direct;
mod http;
mod lifeline;
mod link;
mod pause;
mod power;
mod probe;
mod servers;
mod stand_in;
mod suspicion;
mod vx;

/// The real demo service, as in the tests of the judge.
#[path = "../real/copy.rs"]
#[allow(dead_code)]
mod copy;
#[path = "../real/door.rs"]
#[allow(dead_code)]
mod door;
