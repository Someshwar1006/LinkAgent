//! Every path the agent writes to is derived from the project folder.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;

pub struct Paths {
    pub root: PathBuf,
}

impl Paths {
    /// The binary lives in <root>/bin/, so the folder can be moved freely.
    pub fn find() -> io::Result<Paths> {
        let root = match std::env::var_os("LINKAGENT_HOME") {
            Some(p) => fs::canonicalize(p)?,
            None => {
                let exe = fs::canonicalize(std::env::current_exe()?)?;
                match exe.parent() {
                    Some(d) if d.file_name().is_some_and(|n| n == "bin") => d.parent().unwrap().to_path_buf(),
                    _ => return Err(io::Error::other("run ./linkagent from the project folder, or set LINKAGENT_HOME")),
                }
            }
        };
        let p = Paths { root };
        for d in ["data", "logs", "run"] {
            fs::DirBuilder::new().recursive(true).mode(0o700).create(p.root.join(d))?;
        }
        Ok(p)
    }

    pub fn reminders(&self) -> PathBuf {
        self.root.join("data/reminders.jsonl")
    }
    pub fn actions(&self) -> PathBuf {
        self.root.join("logs/actions.jsonl")
    }
    pub fn agent_log(&self) -> PathBuf {
        self.root.join("logs/agent.log")
    }
    pub fn socket(&self) -> PathBuf {
        self.root.join("run/agent.sock")
    }

    /// Held for the agent's whole life, so two agents never share one store.
    pub fn lock(&self) -> io::Result<Option<File>> {
        let f = OpenOptions::new().create(true).truncate(false).write(true).mode(0o600).open(self.root.join("run/agent.lock"))?;
        // SAFETY: plain flock on a descriptor we own.
        if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(Some(f));
        }
        match io::Error::last_os_error() {
            e if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            e => Err(e),
        }
    }
}

pub fn append(path: &PathBuf, line: &str) -> io::Result<()> {
    let mut f = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    f.write_all(format!("{line}\n").as_bytes())?;
    f.sync_data()
}
