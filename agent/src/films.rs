//! What the phone needs to be a cinema: which videos there are, and a still picture of each.
use crate::files::{locate, Shelf};
use linkagent_core::Entry;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The phone asks for them like for a folder of this name.
pub const LIST: &str = "films:";
/// The phone asks for the still of a video like for a file whose path begins like this.
pub const STILL: &str = "still:";
/// Smaller ones on drives are clips and parts of projects.
const LARGE: u64 = 50 << 20;
const MOST: usize = 1000;

/// One at a time: a still costs a moment of the processor.
static BUSY: Mutex<()> = Mutex::new(());

pub fn is(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "mpg" | "mpeg" | "ts" | "wmv" | "flv" | "3gp")
}

/// The videos in the user's folders and on the drives, the newest first.
pub fn all(shelf: &Shelf) -> Vec<Entry> {
    let own = ["Videos", "Downloads", "Desktop"].map(|f| locate(&shelf.home, f));
    let mut dirs: Vec<(PathBuf, u8, u64)> = own.into_iter().chain([shelf.root.join("data/received")]).map(|p| (p, 0, 1 << 20)).collect();
    for d in &shelf.drives {
        dirs.extend(std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| (f.path(), 0, LARGE)));
    }
    let (mut l, until) = (Vec::new(), Instant::now() + Duration::from_secs(8));
    while let Some((d, deep, least)) = dirs.pop() {
        for f in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (p, name) = (f.path(), f.file_name().to_string_lossy().into_owned());
            // Not links, which can lead in circles, and nothing unfinished.
            let Ok(t) = f.file_type() else { continue };
            if name.starts_with('.') || p == shelf.root || matches!(name.as_str(), "node_modules" | "target") || name.ends_with(".part") {
                continue;
            }
            if t.is_dir() && deep < 6 {
                dirs.push((p, deep + 1, least));
            } else if t.is_file() && is(&p) {
                if let Some(e) = f.metadata().ok().filter(|m| m.len() >= least).map(|m| crate::files::entry(&p, name, &m)) {
                    l.push(e);
                }
            }
        }
        if Instant::now() > until {
            break;
        }
    }
    l.sort_by(|a, b| b.at.cmp(&a.at).then(a.path.cmp(&b.path)));
    l.dedup_by(|a, b| a.path == b.path);
    l.truncate(MOST);
    l
}

/// A small picture out of the video, made once.
pub fn still(shelf: &Shelf, path: &str) -> Result<PathBuf, String> {
    let p = shelf.check(path)?;
    let no = || "There is no picture of that.".to_string();
    let m = std::fs::metadata(&p).ok().filter(|m| m.is_file() && is(&p)).ok_or_else(no)?;
    let mut h = std::hash::DefaultHasher::new();
    (&p, m.len(), m.modified().ok()).hash(&mut h);
    let dir = shelf.root.join("data/stills");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = dir.join(format!("{:016x}.jpg", h.finish()));
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    // From a few minutes in, where the titles are over, or else from wherever there is one.
    for at in ["240", "20", "0"] {
        if to.exists() {
            return Ok(to);
        }
        let new = to.with_extension("new.jpg");
        let mut c = std::process::Command::new("ffmpeg");
        c.args(["-nostdin", "-loglevel", "error", "-protocol_whitelist", "file", "-threads", "1", "-ss", at, "-i"]).arg(&p);
        c.args(["-map", "0:v:0", "-frames:v", "1", "-vf", "scale=480:-2", "-q:v", "5", "-y"]).arg(&new);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        crate::exec::user_env(&mut c);
        let mut child = c.spawn().map_err(|_| "Pictures of videos need ffmpeg.".to_string())?;
        let until = Instant::now() + Duration::from_secs(15);
        while matches!(child.try_wait(), Ok(None)) {
            if Instant::now() > until {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        if std::fs::metadata(&new).is_ok_and(|m| m.len() > 0) {
            let _ = std::fs::rename(&new, &to);
        }
    }
    if to.exists() { Ok(to) } else { Err(no()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_and_still() {
        let home = std::env::temp_dir().join(format!("la-films-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let drive = home.join("media/Big");
        for d in ["Videos/Show", "Videos/.hidden", "Downloads/LinkAgent-1.part/files", "app"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::create_dir_all(drive.join("Films")).unwrap();
        let make = |p: PathBuf, n: u64| std::fs::File::create(p).unwrap().set_len(n).unwrap();
        make(home.join("Videos/Show/one.mkv"), 2 << 20);
        make(home.join("Videos/.hidden/no.mkv"), 2 << 20);
        make(home.join("Videos/tiny.mp4"), 10);
        make(home.join("Videos/a.txt"), 2 << 20);
        make(home.join("Downloads/LinkAgent-1.part/files/half.mkv"), 2 << 20);
        make(drive.join("Films/two.mp4"), 60 << 20);
        make(drive.join("Films/clip.mp4"), 2 << 20);
        let shelf = Shelf { home: home.clone(), root: home.join("app"), drives: vec![home.join("media")] };
        let mut l: Vec<String> = all(&shelf).into_iter().map(|e| e.name).collect();
        l.sort();
        assert_eq!(l, ["one.mkv", "two.mp4"]);
        assert!(still(&shelf, "/etc/passwd").is_err());
        assert!(still(&shelf, &home.join("Videos/a.txt").to_string_lossy()).is_err());
        let film = home.join("Videos/real.mp4");
        let made = std::process::Command::new("ffmpeg").args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=2:s=320x180", "-y"]).arg(&film).status();
        if made.is_ok_and(|s| s.success()) {
            let p = still(&shelf, &film.to_string_lossy()).unwrap();
            assert!(std::fs::metadata(p).unwrap().len() > 1000);
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
