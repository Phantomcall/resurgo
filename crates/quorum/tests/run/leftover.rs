//! A program that still runs, as the pretend cluster's list of processes shows it. It is a real process, so it can really
//! be stopped.

use std::io::{BufRead, BufReader};
use std::os::unix::fs::symlink;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::cluster::Cluster;

pub struct Leftover(Child);

impl Leftover {
    /// Its command line begins with `name` and ends with `words`. In between is what it really does: `script`.
    fn start(cluster: &Cluster, name: &str, script: &str, words: &[&str]) -> Self {
        let mut command = Command::new("bash");
        command.arg0(name).args(["-c", &format!("{script}; echo ready; while :; do sleep 0.02; done")]).args(words);
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        // Before that, it doesn't know yet what to do when it is asked to stop.
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut String::new()).unwrap();
        let number = child.id().to_string();
        symlink(Path::new("/proc").join(&number), cluster.path("processes").join(&number)).unwrap();
        Self(child)
    }

    /// A Lifeline with these settings.
    pub fn lifeline(cluster: &Cluster, settings: &Path, script: &str) -> Self {
        Self::start(cluster, "target/release/resurgo", script, &["--config", settings.to_str().unwrap(), "run"])
    }

    pub fn quorum(cluster: &Cluster) -> Self {
        Self::start(cluster, "target/release/quorum", ":", &["run", "--fault", "power"])
    }

    /// The signal that ended it, or `None` if it still runs.
    pub fn ended_by(&mut self) -> Option<i32> {
        self.0.try_wait().unwrap().map(|status| status.signal().expect("it never ends by itself"))
    }
}

impl Drop for Leftover {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
