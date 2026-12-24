//! Things that take a while: downloads and copies that KDE knows about (its own list, told by the widget), downloads
//! started here, and programs somebody waits for. Nothing polls unless something is running.
use crate::exec::{user_env, Res};
use linkagent_core::chat::{Job, JobAct, Phase};
use linkagent_core::intent::Power;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Instant;
use tokio::process::{Child, Command};

const MAX_JOBS: usize = 40;
/// How long finished ones stay in the list.
const SHOW: i64 = 3600;

/// A download of our own. curl does the work and can go on where it stopped.
struct Fetch {
    url: String,
    part: PathBuf,
    child: Option<Child>,
    /// The last sizes, for the speed.
    seen: Vec<(Instant, u64)>,
}

enum Kind {
    /// KDE's, with its number there.
    Desk(u32),
    Fetch(Box<Fetch>),
    /// A program, by a descriptor that becomes readable when it ends.
    Watch(OwnedFd),
}

struct Entry {
    job: Job,
    kind: Kind,
    /// When it ended.
    ended: Option<i64>,
}

#[derive(Default)]
pub struct Jobs {
    list: Vec<Entry>,
    pub after: Option<Power>,
    /// Keeps the laptop awake while something runs.
    pub awake: Option<OwnedFd>,
    next: u32,
}

const LOST: &str = "The desktop restarted, so I can't tell whether it finished.";

/// Something worth telling.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Done(Job),
    Failed(Job),
}

fn percent(done: u64, total: u64) -> Option<u8> {
    (total > 0).then(|| (done.min(total) as f64 * 100.0 / total as f64) as u8)
}

pub fn left(secs: u64) -> String {
    match secs {
        0..60 => "less than a minute".into(),
        60..120 => "about a minute".into(),
        120..5400 => format!("about {} minutes", (secs + 30) / 60),
        _ => format!("about {} hours", (secs + 1800) / 3600),
    }
}

/// One sentence about a job.
pub fn describe(j: &Job) -> String {
    let n = j.percent.map(|p| format!("{p}% done")).unwrap_or_else(|| "running".into());
    match j.phase {
        Phase::Running => match j.left {
            Some(l) => format!("{} is {n}. It should finish in {}.", j.name, left(l)),
            None => format!("{} is {n}.", j.name),
        },
        Phase::Paused => format!("{} is paused{}.", j.name, j.percent.map(|p| format!(" at {p}%")).unwrap_or_default()),
        Phase::Done => format!("{} is finished.", j.name),
        Phase::Failed if j.note == LOST => format!("I lost sight of {}. {LOST}", j.name),
        Phase::Failed if j.note.is_empty() => format!("{} did not finish.", j.name),
        Phase::Failed => format!("{} did not finish: {}", j.name, j.note),
    }
}

/// A file name from the address, without anything that could lead elsewhere.
fn name_of(url: &str) -> String {
    let whole = url.split(['?', '#']).next().unwrap_or_default();
    let path = whole.split_once("://").map_or(whole, |x| x.1).split_once('/').map_or("", |x| x.1);
    let last = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
    let (mut out, b) = (Vec::new(), last.as_bytes());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(c) => {
                out.push(c);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    let clean = crate::transfer::safe(&String::from_utf8_lossy(&out));
    if last.is_empty() || clean == "file" {
        "download".into()
    } else {
        clean
    }
}

/// A name that is not taken, also not by an unfinished download.
fn free(dir: &Path, name: &str, unfinished: bool) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() < 12 => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (1..)
        .map(|n| if n == 1 { dir.join(name) } else { dir.join(format!("{stem} ({n}){ext}")) })
        .find(|p| {
            let part = p.with_file_name(format!("{}.part", p.file_name().unwrap().to_string_lossy()));
            !p.exists() && !(unfinished && part.exists())
        })
        .unwrap()
}

impl Fetch {
    fn run(&mut self) -> Res<()> {
        let mut c = std::process::Command::new("curl");
        c.args(["--fail", "--location", "--silent", "--show-error", "--proto", "=http,https", "--proto-redir", "=http,https"]);
        c.args(["--continue-at", "-", "--retry", "5", "--retry-connrefused", "--connect-timeout", "20", "--output"]);
        c.arg(&self.part).arg("--").arg(&self.url);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        user_env(&mut c);
        self.child = Some(Command::from(c).kill_on_drop(true).spawn().map_err(|e| format!("Could not run curl: {e}"))?);
        self.seen.clear();
        Ok(())
    }

    fn size(&self) -> u64 {
        std::fs::metadata(&self.part).map_or(0, |m| m.len())
    }
}

/// How large it will be, if the server says so.
async fn length(url: &str) -> Option<u64> {
    let mut c = std::process::Command::new("curl");
    c.args(["--fail", "--location", "--silent", "--head", "--proto", "=http,https", "--proto-redir", "=http,https"]);
    c.args(["--max-time", "10", "--"]).arg(url).stdin(Stdio::null());
    user_env(&mut c);
    let out = Command::from(c).kill_on_drop(true).output().await.ok().filter(|o| o.status.success())?;
    let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
    // After redirects the last one counts.
    text.lines().rev().find_map(|l| l.strip_prefix("content-length:")?.trim().parse().ok()).filter(|n| *n > 0)
}

/// What a download starts with. Asking the server takes a moment, so it happens before the list is touched.
pub struct Start {
    url: String,
    total: u64,
}

pub async fn prepare(url: &str) -> Start {
    Start { url: url.into(), total: length(url).await.unwrap_or(0) }
}

impl Jobs {
    pub fn list(&self) -> Vec<Job> {
        let mut l: Vec<_> = self.list.iter().map(|e| e.job.clone()).collect();
        l.reverse();
        l.sort_by_key(|j| !j.active());
        l
    }

    pub fn active(&self) -> bool {
        self.list.iter().any(|e| e.job.active())
    }

    pub fn running(&self) -> bool {
        self.list.iter().any(|e| e.job.phase == Phase::Running)
    }

    /// Whether anything here has to be looked at regularly.
    pub fn watching(&self) -> bool {
        self.list.iter().any(|e| e.job.phase == Phase::Running && !matches!(e.kind, Kind::Desk(_)))
    }

    /// Whether the widget has told about running jobs.
    pub fn desk_busy(&self) -> bool {
        self.list.iter().any(|e| e.job.active() && matches!(e.kind, Kind::Desk(_)))
    }

    fn id(&mut self) -> String {
        self.next += 1;
        // Different after a restart, so that old lines of the conversation never show a new job.
        format!("j{}-{}", std::process::id(), self.next)
    }

    fn add(&mut self, job: Job, kind: Kind) {
        self.list.push(Entry { job, kind, ended: None });
        if self.list.len() > MAX_JOBS {
            if let Some(i) = self.list.iter().position(|e| !e.job.active()) {
                self.list.remove(i);
            }
        }
    }

    pub fn fetch(&mut self, s: Start, dir: &Path) -> Res<Job> {
        if !dir.is_dir() {
            return Err(format!("There is no folder {}.", dir.display()));
        }
        let to = free(dir, &name_of(&s.url), true);
        let name = to.file_name().unwrap().to_string_lossy().into_owned();
        let part = to.with_file_name(format!("{name}.part"));
        // Made here, so that two downloads cannot pick the same name.
        std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(|e| format!("Could not save it: {e}"))?;
        let mut f = Fetch { url: s.url, part, child: None, seen: Vec::new() };
        f.run()?;
        let id = self.id();
        let percent = percent(0, s.total);
        let by = "LinkAgent".into();
        let job = Job { id, name, by, total: s.total, percent, can_pause: true, can_cancel: true, ..Default::default() };
        self.add(job.clone(), Kind::Fetch(Box::new(f)));
        Ok(job)
    }

    /// Waits for the user's newest program of this name.
    pub fn watch(&mut self, name: &str) -> Res<Job> {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: cannot fail.
        let me = unsafe { libc::getuid() };
        let mut found: Vec<(i32, String)> = Vec::new();
        for p in std::fs::read_dir("/proc").map_err(|e| e.to_string())?.flatten() {
            let Ok(pid) = p.file_name().to_string_lossy().parse::<i32>() else { continue };
            if p.metadata().map_or(true, |m| m.uid() != me) || pid == std::process::id() as i32 {
                continue;
            }
            let comm = std::fs::read_to_string(p.path().join("comm")).unwrap_or_default().trim().to_string();
            if comm.to_lowercase() == name.to_lowercase() {
                found.push((pid, comm));
            }
        }
        let (pid, comm) = found.into_iter().max().ok_or(format!("No program called \"{name}\" is running."))?;
        // SAFETY: a plain system call; the descriptor is ours from here on.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
        if fd < 0 {
            return Err(format!("{comm} just ended."));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let id = self.id();
        let job = Job { id, name: comm, by: "Program".into(), ..Default::default() };
        self.add(job.clone(), Kind::Watch(fd));
        Ok(job)
    }

    /// KDE's list, as the widget sees it. What is missing from it has been cleared away there.
    pub fn desk(&mut self, all: Vec<(u32, Job)>, now: i64) -> Vec<Event> {
        let mut events = Vec::new();
        for (n, mut j) in all {
            j.percent = j.percent.map(|p| p.min(100));
            j.name.truncate((0..=200.min(j.name.len())).rev().find(|i| j.name.is_char_boundary(*i)).unwrap_or(0));
            match self.list.iter_mut().find(|e| matches!(e.kind, Kind::Desk(k) if k == n)) {
                Some(e) => {
                    j.id = e.job.id.clone();
                    if e.job.active() && !j.active() {
                        e.ended = Some(now);
                        events.push(if j.phase == Phase::Done { Event::Done(j.clone()) } else { Event::Failed(j.clone()) });
                    }
                    if j.total == 0 {
                        // Nobody sends the sizes again at the end.
                        (j.total, j.done) = (e.job.total, e.job.total);
                    }
                    e.job = j;
                }
                None if j.active() => {
                    j.id = self.id();
                    self.add(j, Kind::Desk(n));
                }
                None => {}
            }
        }
        events
    }

    /// The desktop is gone, and its jobs with it.
    pub fn desk_gone(&mut self, now: i64) -> Vec<Event> {
        let mut out = Vec::new();
        for e in self.list.iter_mut().filter(|e| e.job.active() && matches!(e.kind, Kind::Desk(_))) {
            e.job.phase = Phase::Failed;
            e.job.note = LOST.into();
            e.ended = Some(now);
            out.push(Event::Failed(e.job.clone()));
        }
        out
    }

    /// Looks at our own downloads and programs.
    pub async fn look(&mut self, now: i64) -> Vec<Event> {
        let mut out = Vec::new();
        for e in &mut self.list {
            if e.job.phase != Phase::Running {
                continue;
            }
            let j = &mut e.job;
            match &mut e.kind {
                Kind::Desk(_) => {}
                Kind::Watch(fd) => {
                    let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                    // SAFETY: one valid pollfd, and no waiting.
                    if unsafe { libc::poll(&mut p, 1, 0) } == 1 {
                        (j.phase, j.percent, e.ended) = (Phase::Done, Some(100), Some(now));
                        out.push(Event::Done(j.clone()));
                    }
                }
                Kind::Fetch(f) => {
                    j.done = f.size();
                    j.percent = percent(j.done, j.total);
                    f.seen.push((Instant::now(), j.done));
                    if f.seen.len() > 8 {
                        f.seen.remove(0);
                    }
                    let (a, b) = (f.seen[0], f.seen[f.seen.len() - 1]);
                    j.speed = (b.1.saturating_sub(a.1) as f64 / b.0.duration_since(a.0).as_secs_f64().max(0.001)) as u64;
                    j.left = (j.speed > 0 && j.total > j.done).then(|| (j.total - j.done) / j.speed);
                    let Some(Ok(Some(code))) = f.child.as_mut().map(|c| c.try_wait()) else { continue };
                    let child = f.child.take();
                    (j.speed, j.left, e.ended) = (0, None, Some(now));
                    if code.success() {
                        let to = free(f.part.parent().unwrap(), &j.name, false);
                        match std::fs::rename(&f.part, &to) {
                            Ok(()) => {
                                j.name = to.file_name().unwrap().to_string_lossy().into_owned();
                                (j.phase, j.percent, j.total) = (Phase::Done, Some(100), j.done);
                                j.note = to.display().to_string();
                                out.push(Event::Done(j.clone()));
                                continue;
                            }
                            Err(e) => j.note = e.to_string(),
                        }
                    } else {
                        let mut text = String::new();
                        if let Some(mut s) = child.and_then(|c| c.stderr) {
                            let _ = tokio::io::AsyncReadExt::read_to_string(&mut s, &mut text).await;
                        }
                        let last = text.lines().last().unwrap_or_default();
                        // "curl: (22) The requested URL returned error: 404"
                        j.note = last.split_once(") ").map_or(last, |x| x.1).chars().take(200).collect();
                    }
                    if j.done == 0 {
                        let _ = std::fs::remove_file(&f.part);
                    }
                    j.phase = Phase::Failed;
                    out.push(Event::Failed(j.clone()));
                }
            }
        }
        self.list.retain(|e| e.ended.is_none_or(|t| t > now - SHOW));
        out
    }

    /// Those meant by some words of their name, or all that `what` applies to.
    pub fn find(&self, words: &str, what: JobAct) -> Vec<Job> {
        let fits = |j: &Job| match what {
            JobAct::Pause => j.phase == Phase::Running && j.can_pause,
            JobAct::Resume => j.phase == Phase::Paused || (j.phase == Phase::Failed && j.by == "LinkAgent"),
            JobAct::Cancel => j.active() && j.can_cancel,
        };
        let named = |j: &Job| {
            let name = j.name.to_lowercase();
            j.id == words || words.split_whitespace().all(|w| name.contains(&w.to_lowercase()))
        };
        self.list.iter().map(|e| &e.job).filter(|j| fits(j) && named(j)).cloned().collect()
    }

    /// Does it, or returns KDE's number when only the desktop can.
    pub fn act(&mut self, id: &str, what: JobAct) -> Res<Option<u32>> {
        let e = self.list.iter_mut().find(|e| e.job.id == id).ok_or("That one is gone.")?;
        match &mut e.kind {
            Kind::Desk(n) => return Ok(Some(*n)),
            Kind::Watch(_) => self.list.retain(|e| e.job.id != id),
            Kind::Fetch(f) => {
                // Ends curl. What it saved stays.
                f.child = None;
                (e.job.speed, e.job.left) = (0, None);
                match what {
                    JobAct::Pause => e.job.phase = Phase::Paused,
                    JobAct::Resume => {
                        if !f.part.exists() {
                            std::fs::write(&f.part, "").map_err(|e| format!("Could not save it: {e}"))?;
                        }
                        f.run()?;
                        (e.job.phase, e.ended) = (Phase::Running, None);
                        e.job.note.clear();
                    }
                    JobAct::Cancel => {
                        let _ = std::fs::remove_file(&f.part);
                        self.list.retain(|e| e.job.id != id);
                    }
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(name_of("https://example.com/a/ubuntu-26.10.iso?x=1"), "ubuntu-26.10.iso");
        assert_eq!(name_of("https://example.com/a/my%20file.zip"), "my file.zip");
        assert_eq!(name_of("https://example.com/%2e%2e%2f%2e%2e%2fetc%2fpasswd"), "passwd");
        assert_eq!(name_of("https://example.com"), "download");
        assert_eq!(name_of("https://example.com/"), "download");
    }

    #[test]
    fn sentences() {
        let mut j = Job { name: "a.iso".into(), percent: Some(64), left: Some(540), ..Default::default() };
        assert_eq!(describe(&j), "a.iso is 64% done. It should finish in about 9 minutes.");
        j.phase = Phase::Paused;
        assert_eq!(describe(&j), "a.iso is paused at 64%.");
    }

    #[test]
    fn desktop_jobs_end_once() {
        let mut j = Jobs::default();
        let job =
            |phase, percent| Job { name: "x.zip".into(), phase, percent: Some(percent), can_pause: true, ..Default::default() };
        assert!(j.desk(vec![(3, job(Phase::Running, 10))], 0).is_empty());
        let id = j.list()[0].id.clone();
        assert!(j.active() && j.desk_busy() && !j.watching());
        assert_eq!(j.act(&id, JobAct::Pause), Ok(Some(3)));
        assert_eq!(j.find("x", JobAct::Pause).len(), 1);
        assert!(j.find("y", JobAct::Pause).is_empty());
        assert_eq!(j.desk(vec![(3, job(Phase::Done, 100))], 0).len(), 1);
        assert!(j.desk(vec![(3, job(Phase::Done, 100))], 0).is_empty());
        assert!(j.desk(vec![(9, job(Phase::Done, 100))], 0).is_empty(), "finished before we ever saw it");
        assert!(!j.active() && j.list().len() == 1);
    }
}
