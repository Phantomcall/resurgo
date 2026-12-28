//! Quorum breaks a real cluster on purpose, records what happened, and decides from that record whether Resurgo kept
//! its five promises. The README beside this crate says what that means and why it is built this way.
//!
//! Every verdict compares two accounts:
//! - [`history`]: what the clients were told.
//! - [`stored`]: what the service still has.
//!
//! Both are refused whole when anything in them is damaged or missing ([`damage`]). A line that was skipped could be the
//! one that shows a lost write, and the run would pass.
//!
//! Their formats are in section 8 of the PRD. They are read here with types of our own, not with those of the programs
//! that write them, so that a mistake there is not repeated here.
//!
//! Together with the times of the fault and the recovery, they are the [`evidence`]. The [`judge`] decides from that
//! alone.
//!
//! [`run`] makes a run, step by step. [`lab`] is how it asks and breaks the cluster, and [`watch`] is what goes on
//! meanwhile. [`keep`] saves a run and reads it again, so that anyone can judge it later.

pub mod damage;
pub mod evidence;
pub mod history;
pub mod http;
pub mod judge;
pub mod keep;
pub mod lab;
pub mod run;
pub mod stored;
pub mod time;
pub mod watch;
