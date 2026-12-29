//! A folder that looks like the test cluster's.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use resurgo_quorum::lab::{Host, Lab, Link, Pause, Power, Servers, Vx};
use tempfile::TempDir;

pub const KEY: &str = "vx_the-key-of-the-cluster";

/// Whether this process still does anything. One that has ended can stay in the list for a moment.
pub fn runs(process: &str) -> bool {
    let state = fs::read_to_string(Path::new("/proc").join(process.trim()).join("stat"));
    state.is_ok_and(|state| !state.rsplit(')').next().unwrap().starts_with(" Z"))
}

pub struct StandIn {
    pub lab: Lab,
    folder: TempDir,
}

impl StandIn {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/lab");
        fs::create_dir(path("remote")).unwrap();
        symlink(here.join("answers"), path("answers")).unwrap();
        // Links, not copies: a program can't start while another test still holds a fresh copy of it open.
        for (program, place) in [
            ("vx", "vx"),
            ("power", "power"),
            ("link", "link"),
            ("pause", "pause"),
            ("ssh", "ssh"),
            ("resurgo", "resurgo"),
            ("sudo", "remote/sudo"),
        ] {
            symlink(here.join("bin").join(program), path(place)).unwrap();
        }
        fs::write(path("key"), format!("{KEY}\n")).unwrap();
        fs::write(path("calls"), "").unwrap();
        let lab = Lab {
            vx: Vx::new(&path("vx"), &path("key")).unwrap(),
            power: Power::new(&path("power"), folder.path()).unwrap(),
            link: Link::new(&path("link"), folder.path()).unwrap(),
            pause: Pause::new(&path("pause"), folder.path()).unwrap(),
            servers: Servers::new(path("ssh"), &path("id")),
            host: Host::new(&path("processes"), folder.path()),
        };
        Self { lab, folder }
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.folder.path().join(file)
    }

    pub fn write(&self, file: &str, text: &str) {
        fs::write(self.path(file), text).unwrap();
    }

    pub fn read(&self, file: &str) -> String {
        fs::read_to_string(self.path(file)).unwrap()
    }
}
