//! Magnet links. libtorrent does the work in a small program of its own; what is not complete stays in a folder of its
//! own next to where it goes, so nothing of the user's is ever written over or deleted.
use crate::exec::{user_env, Res};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CODE: &str = include_str!("torrent.py");
/// So much always stays free on a drive.
const SPARE: u64 = 1 << 30;
/// How long somebody who has it is looked for.
pub const PATIENCE: Duration = Duration::from_secs(15 * 60);

/// What the program said last.
#[derive(Default, Clone, Deserialize)]
#[serde(default)]
pub struct Told {
    pub name: String,
    pub size: u64,
    pub done: u64,
    pub speed: u64,
    pub error: String,
    pub over: bool,
    #[serde(skip)]
    pub ended: bool,
}

pub struct Torrent {
    pub link: String,
    /// Where it goes once it is complete.
    pub to: PathBuf,
    /// Where it is until then.
    pub part: PathBuf,
    child: Option<Child>,
    told: Arc<Mutex<Told>>,
    pub since: Instant,
    pub begun: bool,
}

/// What is kept for after a restart.
#[derive(Serialize, Deserialize)]
pub struct Kept {
    pub link: String,
    pub to: PathBuf,
    pub part: PathBuf,
    pub name: String,
    pub total: u64,
    pub done: u64,
    pub paused: bool,
}

/// The link with only what is needed: what it is, its name and who helps to find it. None if it is no magnet link.
pub fn link(text: &str) -> Option<String> {
    let all = text.get(..8).filter(|s| s.eq_ignore_ascii_case("magnet:?")).map(|_| &text[8..])?;
    let known = |v: &str| {
        let low = v.replace("%3A", ":").replace("%3a", ":").to_ascii_lowercase();
        let hex = |s: &str| s.bytes().all(|b| b.is_ascii_hexdigit());
        match (low.strip_prefix("urn:btih:"), low.strip_prefix("urn:btmh:")) {
            (Some(h), _) => (h.len() == 40 && hex(h)) || (h.len() == 32 && h.bytes().all(|b| b.is_ascii_alphanumeric())),
            (_, Some(h)) => h.len() == 68 && hex(h),
            _ => false,
        }
    };
    let mut found = false;
    let keep: Vec<&str> = all
        .split('&')
        .filter(|p| match p.split_once('=') {
            Some((k, v)) if k == "xt" || k.starts_with("xt.") => {
                found |= known(v);
                known(v)
            }
            Some((k, _)) => k == "dn" || k == "tr" || k.starts_with("tr."),
            None => false,
        })
        .collect();
    found.then(|| format!("magnet:?{}", keep.join("&")))
}

/// What it is, whatever its name and helpers.
pub fn same(a: &str, b: &str) -> bool {
    let id = |l: &str| l[8..].split('&').find(|p| p.starts_with("xt")).map(|p| p.to_ascii_lowercase());
    id(a) == id(b)
}

/// The name in the link.
pub fn title(link: &str) -> String {
    let raw = link[8..].split('&').find_map(|p| p.strip_prefix("dn=")).unwrap_or_default().replace('+', " ");
    let name = crate::jobs::plain(&raw);
    if name.trim().is_empty() { "the torrent".into() } else { crate::transfer::safe(&name) }
}

/// Whether so much more fits there, and how much is free.
pub fn fits(dir: &Path, more: u64) -> (bool, u64) {
    let free = crate::alerts::space(dir).map_or(0, |s| s.0);
    (free >= more.saturating_add(SPARE), free)
}

impl Torrent {
    pub fn new(link: String, to: &Path) -> Res<Torrent> {
        let part = Self::folder(to)?;
        let mut t = Self::kept(link, to.into(), part);
        t.run()?;
        Ok(t)
    }

    pub fn kept(link: String, to: PathBuf, part: PathBuf) -> Torrent {
        Torrent { link, to, part, child: None, told: Arc::default(), since: Instant::now(), begun: false }
    }

    fn folder(to: &Path) -> Res<PathBuf> {
        let mut id = linkagent_core::hex(&linkagent_core::random());
        id.truncate(8);
        let part = to.join(format!("LinkAgent-{id}.part"));
        std::fs::create_dir(&part).map_err(|e| format!("Could not save it in {}: {e}", to.display()))?;
        Ok(part)
    }

    pub fn told(&self) -> Told {
        self.told.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn run(&mut self) -> Res<()> {
        self.stop();
        if !self.part.is_dir() {
            return Err("What I have of it is not there. Is its drive connected?".into());
        }
        let mut c = std::process::Command::new("/usr/bin/python3");
        c.args(["-I", "-c", CODE, &self.link]).arg(&self.part);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        user_env(&mut c);
        let mut child = c.spawn().map_err(|e| format!("Could not run Python: {e}"))?;
        let out = child.stdout.take().ok_or("no output")?;
        let told = Arc::new(Mutex::new(Told::default()));
        (self.told, self.child, self.since, self.begun) = (told.clone(), Some(child), Instant::now(), false);
        std::thread::spawn(move || {
            for l in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                let Ok(n) = serde_json::from_str::<Told>(&l) else { continue };
                let mut t = told.lock().unwrap_or_else(|e| e.into_inner());
                // The last lines only say how it ended.
                *t = if n.over || !n.error.is_empty() { Told { over: n.over, error: n.error, ..t.clone() } } else { n };
            }
            told.lock().unwrap_or_else(|e| e.into_inner()).ended = true;
        });
        Ok(())
    }

    /// There is room, so it may begin.
    pub fn go(&mut self) {
        self.begun = true;
        if let Some(i) = self.child.as_mut().and_then(|c| c.stdin.as_mut()) {
            let _ = i.write_all(b"go\n").and_then(|()| i.flush());
        }
    }

    /// Ends the program, which first writes down how far it is.
    pub fn stop(&mut self) {
        if let Some(c) = self.child.take() {
            std::thread::spawn(move || end(c));
        }
    }

    /// Ends it and deletes what there is of it.
    pub fn drop_all(&mut self) {
        let (c, part) = (self.child.take(), self.part.clone());
        std::thread::spawn(move || {
            if let Some(c) = c {
                end(c);
            }
            let _ = std::fs::remove_dir_all(part);
        });
    }

    /// From now on it goes to another drive. What is known about it comes along.
    pub fn place(&mut self, to: &Path) -> Res<()> {
        let part = Self::folder(to)?;
        if let Some(c) = self.child.take() {
            end(c);
        }
        let _ = std::fs::copy(self.part.join("resume"), part.join("resume"));
        let _ = std::fs::remove_dir_all(&self.part);
        (self.to, self.part) = (to.into(), part);
        self.run()
    }

    /// It is complete: puts it where it belongs and says where that is.
    pub fn settle(&mut self) -> Res<PathBuf> {
        if let Some(c) = self.child.take() {
            end(c);
        }
        let why = |e: std::io::Error| format!("It is complete, but I could not move it out of {}: {e}", self.part.display());
        let mut last = Err("It is empty.".to_string());
        for f in std::fs::read_dir(self.part.join("files")).map_err(why)?.flatten() {
            let to = crate::jobs::free(&self.to, &f.file_name().to_string_lossy(), false);
            std::fs::rename(f.path(), &to).map_err(why)?;
            last = Ok(to);
        }
        let at = last?;
        let _ = std::fs::remove_dir_all(&self.part);
        Ok(at)
    }
}

impl Drop for Torrent {
    fn drop(&mut self) {
        self.stop();
    }
}

fn end(mut c: Child) {
    drop(c.stdin.take());
    for _ in 0..80 {
        if !matches!(c.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = c.kill();
    let _ = c.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links() {
        let h = "0123456789abcdef0123456789ABCDEF01234567";
        let l = link(&format!("magnet:?xt=urn:btih:{h}&dn=My+Film%20%282008%29.mkv&tr=udp%3A%2F%2Fa&ws=http%3A%2F%2F10.0.0.1&x.pe=1.2.3.4:5")).unwrap();
        assert_eq!(l, format!("magnet:?xt=urn:btih:{h}&dn=My+Film%20%282008%29.mkv&tr=udp%3A%2F%2Fa"));
        assert_eq!(title(&l), "My Film (2008).mkv");
        assert_eq!(title(&format!("magnet:?xt=urn:btih:{h}")), "the torrent");
        assert!(same(&l, &format!("magnet:?xt=urn:btih:{}", h.to_lowercase())));
        for bad in ["magnet:?dn=x", "magnet:?xt=urn:btih:123", "magnet:?xt=urn:sha1:abc", "https://a.b", "magn", "magnet:?"] {
            assert!(link(bad).is_none(), "{bad}");
        }
    }
}
