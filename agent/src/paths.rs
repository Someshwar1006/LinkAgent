//! Every path the agent writes to is derived from the project folder.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tokio::io::{unix::AsyncFd, Interest};
use tokio::sync::mpsc;

pub struct Paths {
    pub root: PathBuf,
}

/// Where LinkAgent is built, if that is not where it lives: "source" in its folder leads there. What is in it, such as the
/// key that signs the app, is as private as the rest.
pub fn workshop(root: &Path) -> Option<PathBuf> {
    root.join("source").canonicalize().ok()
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
        // The phone trusts the key that the app was installed with. Whoever starts Android's debugging service next, this
        // agent or a window with a phone app, brings it along.
        let key = p.root.join(".toolchain/android-user/.android/adbkey");
        if std::env::var_os("ADB_VENDOR_KEYS").is_none() && key.exists() {
            std::env::set_var("ADB_VENDOR_KEYS", key);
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

/// What could not be written yet because the folder is not there.
enum Late {
    Line(PathBuf, String),
    File(PathBuf, Vec<u8>),
}

/// The folder may be on a drive that loses its power while the laptop goes on. The agent then keeps what it would have
/// written, in order, and writes it once the drive is back. None in the short commands, where a failure has to show.
static LATE: Mutex<Option<Vec<Late>>> = Mutex::new(None);
/// Days of ordinary use.
const MOST_LATE: usize = 20_000;

pub fn keep_late() {
    LATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default();
}

pub fn append(path: &Path, line: &str) -> io::Result<()> {
    save(Late::Line(path.into(), line.into()))
}

/// Written beside the target and renamed, so a power cut leaves the old or the new file, never half of one.
pub fn replace(path: &Path, data: &[u8]) -> io::Result<()> {
    save(Late::File(path.into(), data.into()))
}

fn write(what: &Late) -> io::Result<()> {
    match what {
        Late::Line(path, line) => {
            let mut f = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
            f.write_all(format!("{line}\n").as_bytes())?;
            f.sync_data()
        }
        Late::File(path, data) => {
            let tmp = path.with_extension("new");
            let mut f = OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&tmp)?;
            f.write_all(data)?;
            f.sync_data()?;
            fs::rename(tmp, path)
        }
    }
}

fn save(what: Late) -> io::Result<()> {
    let mut late = LATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(l) = late.as_mut() else { return write(&what) };
    // In order: a line that waits comes before a newer one.
    let r = catch_up(l).and_then(|()| write(&what));
    let (Late::Line(path, _) | Late::File(path, _)) = &what;
    match r {
        Err(e) if gone(&e, path) && l.len() < MOST_LATE => {
            if let Late::File(p, _) = &what {
                l.retain(|x| !matches!(x, Late::Line(q, _) | Late::File(q, _) if q == p));
            }
            l.push(what);
            Ok(())
        }
        r => r,
    }
}

fn catch_up(l: &mut Vec<Late>) -> io::Result<()> {
    let mut n = 0;
    let r = l.iter().try_for_each(|x| write(x).inspect(|()| n += 1));
    l.drain(..n);
    r
}

/// Writes what had to wait, and says how much is still left.
pub fn write_late() -> usize {
    LATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().map_or(0, |l| {
        let _ = catch_up(l);
        l.len()
    })
}

/// The drive is gone, or about to be, as opposed to being full.
fn gone(e: &io::Error, path: &Path) -> bool {
    let broken = [libc::EIO, libc::ENODEV, libc::ENXIO, libc::EROFS, libc::ESTALE];
    e.raw_os_error().is_some_and(|n| broken.contains(&n)) || !path.parent().is_some_and(Path::exists)
}

/// Which mount an open file is on. A drive that was away and came back is another mount at the same place.
fn mount(f: &File) -> Option<String> {
    let t = fs::read_to_string(format!("/proc/self/fdinfo/{}", f.as_raw_fd())).ok()?;
    t.lines().find_map(|l| l.strip_prefix("mnt_id:")).map(|n| n.trim().to_string())
}

/// Where the folder is, seen from an agent that holds `lock`.
#[derive(Debug, PartialEq)]
pub enum Folder {
    Here,
    Away,
    /// Back, but without our lock and socket.
    Back,
}

impl Paths {
    pub fn folder(&self, lock: &File) -> Folder {
        match File::open(self.root.join("run")) {
            Ok(f) if mount(&f) == mount(lock) => Folder::Here,
            Ok(_) => Folder::Back,
            Err(_) => Folder::Away,
        }
    }

    /// After the drive came back the log on it is another file.
    pub fn reopen_log(&self) {
        let log = self.agent_log();
        for fd in [1, 2] {
            if fs::read_link(format!("/proc/self/fd/{fd}")).is_ok_and(|p| p.ends_with("logs/agent.log")) {
                if let Ok(f) = OpenOptions::new().create(true).append(true).mode(0o600).open(&log) {
                    // SAFETY: both are open descriptors of this process.
                    unsafe { libc::dup2(f.as_raw_fd(), fd) };
                }
            }
        }
    }
}

/// Says so whenever a drive comes or goes. Costs nothing in between.
pub async fn drives_change(tx: mpsc::Sender<crate::lan::Msg>) {
    let Ok(f) = File::open("/proc/self/mountinfo") else { return };
    // SAFETY: the file stays inside the AsyncFd and is never closed or swapped before it.
    let Ok(fd) = (unsafe { AsyncFd::register_with_interest(f, Interest::PRIORITY | Interest::ERROR) }) else { return };
    loop {
        let Ok(mut g) = fd.ready(Interest::PRIORITY | Interest::ERROR).await else { return };
        g.clear_ready();
        drop(g);
        // Several changes come together.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        if tx.send(crate::lan::Msg::Drives).await.is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The only test that turns this on, so the others in this process keep seeing failures at once.
    #[test]
    fn keeps_what_cannot_be_written() {
        let root = std::env::temp_dir().join(format!("linkagent-test-{}-late", std::process::id()));
        let (here, away) = (root.join("here"), root.join("away"));
        fs::create_dir_all(&here).unwrap();
        let mut l = Vec::new();
        let (a, b) = (here.join("a"), here.join("b"));
        write(&Late::Line(a.clone(), "one".into())).unwrap();
        fs::rename(&here, &away).unwrap();
        let e = write(&Late::Line(a.clone(), "two".into())).unwrap_err();
        assert!(gone(&e, &a));
        l.push(Late::Line(a.clone(), "two".into()));
        l.push(Late::File(b.clone(), b"all".to_vec()));
        l.push(Late::Line(a.clone(), "three".into()));
        assert!(catch_up(&mut l).is_err());
        assert_eq!(l.len(), 3);
        fs::rename(&away, &here).unwrap();
        catch_up(&mut l).unwrap();
        assert!(l.is_empty());
        assert_eq!(fs::read_to_string(&a).unwrap(), "one\ntwo\nthree\n");
        assert_eq!(fs::read_to_string(&b).unwrap(), "all");
        // A full disk is something else.
        assert!(!gone(&io::Error::from_raw_os_error(libc::ENOSPC), &a));
        fs::remove_dir_all(root).unwrap();
    }
}
