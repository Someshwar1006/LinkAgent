//! Things that take a while: downloads and copies that KDE knows about (its own list, told by the widget), downloads
//! started here, and programs somebody waits for. Nothing polls unless something is running.
use crate::exec::{user_env, Res};
use crate::torrent::{self, Torrent};
use linkagent_core::chat::{Job, JobAct, Phase};
use linkagent_core::intent::Power;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};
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
    Torrent(Box<Torrent>),
    /// A game that Steam installs, by its number there, and since when.
    Steam(PathBuf, u32, Instant),
    /// A program, by a descriptor that becomes readable when it ends. A script may also just rest after its last piece of work.
    Watch(OwnedFd, Option<Pulse>),
    /// A session of Claude Code, by its log and when that was last looked at.
    Talk(PathBuf, Option<std::time::SystemTime>),
}

/// Whether a script that somebody waits for still works.
struct Pulse {
    pid: u32,
    worked: f64,
    at: Instant,
    /// It has worked since somebody waits, and since when it does not.
    busy: bool,
    quiet: Option<Instant>,
}

/// So often it is looked at, and after so long without work it counts as done.
const BEAT: Duration = Duration::from_secs(30);
const QUIET: Duration = Duration::from_secs(5 * 60);

impl Pulse {
    fn new(pid: u32, worked: f64, at: Instant) -> Pulse {
        Pulse { pid, worked, at, busy: false, quiet: None }
    }

    /// `worked`: for how many seconds it has worked in all. True once it is done.
    fn feel(&mut self, worked: f64, now: Instant) -> bool {
        let share = (worked - self.worked) / now.duration_since(self.at).as_secs_f64().max(0.001);
        (self.worked, self.at) = (worked, now);
        if share > 0.03 {
            (self.busy, self.quiet) = (true, None);
            return false;
        }
        self.busy && now.duration_since(*self.quiet.get_or_insert(now)) >= QUIET
    }
}

struct Entry {
    job: Job,
    kind: Kind,
    /// When it ended.
    ended: Option<i64>,
}

#[derive(Default)]
pub struct Jobs {
    /// What Steam downloads, and what of it nobody wants to see here.
    steam: crate::steam::Pulse,
    hidden: Vec<u32>,
    list: Vec<Entry>,
    pub after: Option<Power>,
    /// Keeps the laptop awake while something runs.
    pub awake: Option<OwnedFd>,
    next: u32,
    /// Where the torrents are written down, so that they go on after a restart.
    pub book: Option<PathBuf>,
}

/// Claude writes all the time while it works. After so many seconds without a word it needs somebody.
const SILENT: u64 = 20 * 60;

const LOST: &str = "The desktop restarted, so I can't tell whether it finished.";

/// Something worth telling.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Done(Job),
    Failed(Job),
    /// It waits, because its drive has less room than it needs. Free and needed bytes.
    Full(Job, u64, u64),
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
        Phase::Done if j.by == "Claude" && !j.note.is_empty() => format!("{} is finished. It said: \u{201c}{}\u{201d}", j.name, j.note),
        Phase::Done if j.by == "Program" && !j.note.is_empty() => format!("{} looks finished. {}", j.name, j.note),
        Phase::Done => format!("{} is finished.", j.name),
        Phase::Failed if j.by == "Claude" => format!("{} {}", j.name, j.note),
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
    let clean = crate::transfer::safe(&plain(last));
    if last.is_empty() || clean == "file" {
        "download".into()
    } else {
        clean
    }
}

/// Without the %20 of addresses.
pub fn plain(text: &str) -> String {
    let (mut out, b) = (Vec::new(), text.as_bytes());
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
    String::from_utf8_lossy(&out).into_owned()
}

/// A name that is not taken, also not by an unfinished download.
pub fn free(dir: &Path, name: &str, unfinished: bool) -> PathBuf {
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
        // One that does not fit waits until somebody says where to.
        let full = !torrent::fits(dir, s.total).0 && s.total > 0;
        if !full {
            f.run()?;
        }
        let id = self.id();
        let percent = percent(0, s.total);
        let by = "LinkAgent".into();
        let phase = if full { Phase::Paused } else { Phase::Running };
        let job = Job { id, name, by, phase, total: s.total, percent, can_pause: true, can_cancel: true, ..Default::default() };
        self.add(job.clone(), Kind::Fetch(Box::new(f)));
        Ok(job)
    }

    /// Starts with a magnet link, or finds the one that is at it already.
    pub fn magnet(&mut self, link: &str, dir: &Path) -> Res<Job> {
        if !dir.is_dir() {
            return Err(format!("There is no folder {}.", dir.display()));
        }
        let has = |e: &&Entry| e.job.active() && matches!(&e.kind, Kind::Torrent(t) if torrent::same(&t.link, link));
        if let Some(e) = self.list.iter().find(has) {
            return Err(format!("{} That one is on the list already.", describe(&e.job)));
        }
        let t = Torrent::new(link.into(), dir)?;
        let job = Job { id: self.id(), name: torrent::title(link), by: "LinkAgent".into(), can_pause: true, can_cancel: true, ..Default::default() };
        self.add(job.clone(), Kind::Torrent(Box::new(t)));
        self.keep();
        Ok(job)
    }

    /// Follows a game that Steam was asked to install.
    pub fn steam(&mut self, home: &Path, id: u32, name: &str) -> Job {
        if let Some(e) = self.list.iter().find(|e| e.job.active() && matches!(e.kind, Kind::Steam(_, n, _) if n == id)) {
            return e.job.clone();
        }
        let job = Job { id: self.id(), name: name.into(), by: "Steam".into(), ..Default::default() };
        self.add(job.clone(), Kind::Steam(home.into(), id, Instant::now()));
        job
    }

    /// Finds what was started in Steam itself. Says whether that changed anything.
    pub fn steam_scan(&mut self, home: &Path) -> bool {
        let now = self.steam.feel(home);
        let mut changed = false;
        for (id, name) in &now {
            let e = self.list.iter_mut().find(|e| e.job.active() && matches!(e.kind, Kind::Steam(_, n, _) if n == *id));
            match e {
                Some(e) if e.job.phase == Phase::Paused => {
                    e.job.phase = Phase::Running;
                    e.job.note.clear();
                    changed = true;
                }
                Some(_) => {}
                None if self.hidden.contains(id) => {}
                None => {
                    self.steam(home, *id, name);
                    changed = true;
                }
            }
        }
        // One that was stopped may have ended meanwhile.
        for e in self.list.iter_mut().filter(|e| e.job.phase == Phase::Paused) {
            if let Kind::Steam(h, id, _) = &e.kind {
                if crate::steam::state(h, *id).is_none_or(|s| s.ready) {
                    e.job.phase = Phase::Running;
                    changed = true;
                }
            }
        }
        if self.steam.rests(Instant::now()) {
            self.hidden.clear();
        }
        changed
    }

    /// The one that waits for a drive with more room: its id and how much it needs.
    pub fn homeless(&self) -> Option<(String, u64)> {
        let e = self.list.iter().rev().find(|e| {
            let to = match &e.kind {
                Kind::Torrent(t) => &t.to,
                Kind::Fetch(f) => f.part.parent().unwrap_or(Path::new("/")),
                _ => return false,
            };
            e.job.phase == Phase::Paused && e.job.total > 0 && !torrent::fits(to, e.job.total - e.job.done.min(e.job.total)).0
        })?;
        Some((e.job.id.clone(), e.job.total))
    }

    /// Puts it into this folder instead, and goes on.
    pub fn place(&mut self, id: &str, dir: &Path) -> Res<Job> {
        let e = self.list.iter_mut().find(|e| e.job.id == id).ok_or("That one is gone.")?;
        match &mut e.kind {
            Kind::Torrent(t) => t.place(dir)?,
            Kind::Fetch(f) => {
                f.child = None;
                let part = free(dir, &e.job.name, true);
                let part = part.with_file_name(format!("{}.part", part.file_name().unwrap().to_string_lossy()));
                std::fs::OpenOptions::new().write(true).create_new(true).open(&part).map_err(|e| format!("Could not save it: {e}"))?;
                let _ = std::fs::remove_file(&f.part);
                f.part = part;
                f.run()?;
            }
            _ => return Err("That one stays where it is.".into()),
        }
        (e.job.phase, e.job.done, e.ended) = (Phase::Running, 0, None);
        e.job.note.clear();
        let j = e.job.clone();
        self.keep();
        Ok(j)
    }

    /// Writes the unfinished torrents down.
    fn keep(&self) {
        let Some(at) = &self.book else { return };
        let l: Vec<torrent::Kept> = self
            .list
            .iter()
            .filter(|e| e.job.phase != Phase::Done)
            .filter_map(|e| match &e.kind {
                Kind::Torrent(t) => Some(torrent::Kept {
                    link: t.link.clone(),
                    to: t.to.clone(),
                    part: t.part.clone(),
                    name: e.job.name.clone(),
                    total: e.job.total,
                    done: e.job.done,
                    paused: e.job.phase != Phase::Running,
                }),
                _ => None,
            })
            .collect();
        let new = at.with_extension("new");
        let r = serde_json::to_vec(&l).map_err(std::io::Error::other).and_then(|b| std::fs::write(&new, b)).and_then(|()| std::fs::rename(&new, at));
        if let Err(e) = r {
            eprintln!("torrents: {e}");
        }
    }

    /// Goes on with those from before a restart.
    pub fn restore(&mut self, book: PathBuf) {
        let l: Vec<torrent::Kept> = std::fs::read(&book).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        self.book = Some(book);
        for k in l {
            let mut t = Torrent::kept(k.link, k.to, k.part);
            let mut job = Job { id: self.id(), name: k.name, by: "LinkAgent".into(), total: k.total, done: k.done, percent: percent(k.done, k.total), can_pause: true, can_cancel: true, ..Default::default() };
            if k.paused {
                job.phase = Phase::Paused;
            } else if let Err(e) = t.run() {
                (job.phase, job.note) = (Phase::Paused, e);
            }
            self.add(job, Kind::Torrent(Box::new(t)));
        }
    }

    /// Waits for whatever that means: Claude, a program of this name, or a build or a script that is at work.
    pub fn watch(&mut self, name: &str, home: &Path, now: i64) -> Res<Vec<Job>> {
        if name == "claude" {
            let l = crate::works::at_work(home, now);
            if l.is_empty() {
                return Err("Claude is not at work right now, so there is nothing to wait for.".into());
            }
            return Ok(l.into_iter().map(|(log, name)| self.follow(name, "Claude", Kind::Talk(log, None))).collect());
        }
        let proc = Path::new("/proc");
        let mut script = false;
        let run = || {
            let r = crate::works::find(proc, name)?;
            script = !r.known;
            Some((r.pid as i32, r.name))
        };
        let none = || if name.is_empty() { "Nothing is running that I could wait for.".to_string() } else { format!("No \"{name}\" is running right now.") };
        let (pid, title) = program(name)?.or_else(run).ok_or_else(none)?;
        // SAFETY: a plain system call; the descriptor is ours from here on.
        let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) } as i32;
        if fd < 0 {
            return Err(format!("{title} just ended."));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let pulse = script.then(|| Pulse::new(pid as u32, crate::works::worked(proc, pid as u32), Instant::now()));
        Ok(vec![self.follow(title, "Program", Kind::Watch(fd, pulse))])
    }

    /// One that somebody waits for, once.
    fn follow(&mut self, name: String, by: &str, kind: Kind) -> Job {
        if let Some(e) = self.list.iter().find(|e| e.job.active() && e.job.by == by && e.job.name == name) {
            return e.job.clone();
        }
        let job = Job { id: self.id(), name, by: by.into(), ..Default::default() };
        self.add(job.clone(), kind);
        job
    }
}

/// The user's newest program of this name.
fn program(name: &str) -> Res<Option<(i32, String)>> {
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
    Ok(found.into_iter().max())
}

impl Jobs {
    /// KDE's list, as the widget sees it. What is missing from it has been cleared away there.
    pub fn desk(&mut self, all: Vec<(u32, Job)>, now: i64) -> Vec<Event> {
        let mut events = Vec::new();
        for (n, mut j) in all {
            j.percent = j.percent.map(|p| p.min(100));
            // A browser sometimes calls a file by its whole address.
            if let Some((n, _)) = j.name.split_once('?').filter(|(n, _)| !n.is_empty()) {
                j.name = n.into();
            }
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
                Kind::Watch(fd, pulse) => {
                    if let Some(p) = pulse.as_mut().filter(|p| p.at.elapsed() >= BEAT) {
                        if p.feel(crate::works::worked(Path::new("/proc"), p.pid), Instant::now()) {
                            (j.phase, j.percent, e.ended) = (Phase::Done, Some(100), Some(now));
                            j.note = "It has done nothing for 5 minutes.".into();
                            out.push(Event::Done(j.clone()));
                            continue;
                        }
                    }
                    let mut p = libc::pollfd { fd: fd.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                    // SAFETY: one valid pollfd, and no waiting.
                    if unsafe { libc::poll(&mut p, 1, 0) } == 1 {
                        (j.phase, j.percent, e.ended) = (Phase::Done, Some(100), Some(now));
                        out.push(Event::Done(j.clone()));
                    }
                }
                Kind::Talk(log, seen) => {
                    let at = std::fs::metadata(&*log).and_then(|m| m.modified()).ok();
                    let quiet = at.and_then(|t| t.elapsed().ok()).map_or(0, |d| d.as_secs());
                    if at.is_some() && (*seen == at && quiet < SILENT || quiet < 3) {
                        continue;
                    }
                    *seen = at;
                    if let Some(said) = crate::works::answered(log) {
                        (j.phase, j.percent, j.note, e.ended) = (Phase::Done, Some(100), said, Some(now));
                        out.push(Event::Done(j.clone()));
                    } else if at.is_none() || quiet >= SILENT {
                        (j.phase, e.ended) = (Phase::Failed, Some(now));
                        j.note = "has said nothing for 20 minutes. It may be waiting for you.".into();
                        out.push(Event::Failed(j.clone()));
                    }
                }
                Kind::Steam(home, id, since) => match crate::steam::state(home, *id) {
                    Some(s) if s.ready => {
                        // Nothing of it is to be sent anywhere, so it has no size.
                        (j.phase, j.percent, j.total, j.speed, j.left, e.ended) = (Phase::Done, Some(100), 0, 0, None, Some(now));
                        out.push(Event::Done(j.clone()));
                    }
                    Some(s) => {
                        let p = &self.steam;
                        (j.done, j.total) = (s.done.max((s.total as f64 * p.part) as u64).max(j.done).min(s.total), s.total);
                        j.percent = percent(j.done, j.total);
                        j.speed = (s.total as f64 * p.pace) as u64;
                        j.left = (j.speed > 0).then(|| (j.total - j.done) / j.speed);
                        if s.total > 0 && since.elapsed() > Duration::from_secs(90) && p.rests(Instant::now()) {
                            (j.phase, j.speed, j.left) = (Phase::Paused, 0, None);
                            j.note = "Paused or waiting in Steam.".into();
                        }
                    }
                    // Nobody pressed "Install" there.
                    None if since.elapsed() > Duration::from_secs(20 * 60) || j.total > 0 => {
                        (j.phase, j.note, e.ended) = (Phase::Failed, "It was not installed in Steam.".into(), Some(now));
                        out.push(Event::Failed(j.clone()));
                    }
                    None => {}
                },
                Kind::Torrent(t) => {
                    let s = t.told();
                    if !s.name.is_empty() {
                        j.name = crate::transfer::safe(&s.name);
                    }
                    if s.size > 0 {
                        (j.total, j.done, j.speed) = (s.size, s.done.min(s.size), s.speed);
                        j.percent = percent(j.done, j.total);
                        j.left = (s.speed > 0).then(|| (j.total - j.done) / s.speed);
                    }
                    if s.size > 0 && !t.begun && !s.ended {
                        let (ok, free) = torrent::fits(&t.to, j.total - j.done);
                        if ok {
                            t.go();
                        } else {
                            t.stop();
                            (j.phase, j.speed, j.left) = (Phase::Paused, 0, None);
                            j.note = "It needs more room.".into();
                            out.push(Event::Full(j.clone(), free, j.total));
                        }
                        continue;
                    }
                    let alone = s.size == 0 && t.since.elapsed() > torrent::PATIENCE;
                    if !s.ended && s.error.is_empty() && !alone {
                        continue;
                    }
                    (j.speed, j.left, e.ended) = (0, None, Some(now));
                    let r = if s.over {
                        t.settle()
                    } else {
                        t.stop();
                        Err(if alone {
                            "Nobody who has it is online right now.".into()
                        } else if s.error.is_empty() {
                            "The program that downloads it ended.".into()
                        } else {
                            s.error
                        })
                    };
                    match r {
                        Ok(at) => {
                            j.name = at.file_name().unwrap_or_default().to_string_lossy().into_owned();
                            (j.phase, j.percent, j.done, j.note) = (Phase::Done, Some(100), j.total, at.display().to_string());
                            out.push(Event::Done(j.clone()));
                        }
                        Err(why) => {
                            (j.phase, j.note) = (Phase::Failed, why);
                            out.push(Event::Failed(j.clone()));
                        }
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
        if !out.is_empty() {
            self.keep();
        }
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
            // Steam goes on with it. Only here it is not shown any more.
            Kind::Steam(_, n, _) if what == JobAct::Cancel => {
                let n = *n;
                self.hidden.push(n);
                self.list.retain(|e| e.job.id != id);
            }
            Kind::Steam(..) => return Err("That is only possible in Steam itself.".into()),
            Kind::Watch(..) | Kind::Talk(..) => self.list.retain(|e| e.job.id != id),
            Kind::Torrent(t) => {
                (e.job.speed, e.job.left) = (0, None);
                match what {
                    JobAct::Pause => {
                        t.stop();
                        e.job.phase = Phase::Paused;
                    }
                    JobAct::Resume => {
                        t.run()?;
                        (e.job.phase, e.ended) = (Phase::Running, None);
                        e.job.note.clear();
                    }
                    JobAct::Cancel => {
                        t.drop_all();
                        self.list.retain(|e| e.job.id != id);
                    }
                }
                self.keep();
            }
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
    fn a_script_that_rests() {
        let t = Instant::now();
        let at = |n: u64| t + Duration::from_secs(n);
        let mut p = Pulse::new(1, 10.0, t);
        // It has not begun yet, however long that takes.
        assert!((1..40).all(|i| !p.feel(10.0, at(i * 30))));
        assert!(!p.feel(40.0, at(1200)) && !p.feel(40.1, at(1230)));
        // A short rest between two pieces of work.
        assert!(!p.feel(40.2, at(1500)) && !p.feel(60.0, at(1530)) && !p.feel(60.1, at(1560)));
        assert!(!p.feel(60.2, at(1830)) && p.feel(60.3, at(1870)));
    }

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
