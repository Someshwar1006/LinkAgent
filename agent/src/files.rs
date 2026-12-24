//! Tidying one of the user's own folders into subfolders, with a log that lets it be undone.
//! Files are only ever renamed inside that folder: never deleted, never overwritten, never opened.
use linkagent_core::hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::ffi::CString;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

pub const FOLDERS: [&str; 6] = ["Downloads", "Desktop", "Documents", "Pictures", "Music", "Videos"];
const MAX_FILES: usize = 2000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    Type,
    Month,
}

pub struct Tidy {
    folder: String,
    moves: Vec<(PathBuf, PathBuf)>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    Moved { plan: String, from: PathBuf, to: PathBuf },
    Undone { undone: String },
}

fn kind(ext: &str) -> &'static str {
    match ext {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "bmp" | "heic" | "avif" | "tif" | "tiff" | "ico" => "Images",
        "mp4" | "mkv" | "webm" | "mov" | "avi" | "m4v" | "wmv" => "Videos",
        "mp3" | "flac" | "ogg" | "opus" | "wav" | "m4a" | "aac" => "Audio",
        "pdf" | "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "epub" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx"
        | "odp" => "Documents",
        "zip" | "tar" | "gz" | "xz" | "zst" | "bz2" | "7z" | "rar" | "tgz" => "Archives",
        "iso" | "img" | "deb" | "rpm" | "appimage" | "exe" | "msi" | "apk" | "flatpakref" => "Installers",
        _ => "Other",
    }
}

/// Where the user's folder of this name is. Desktops let people rename or move them.
pub fn locate(home: &Path, folder: &str) -> PathBuf {
    let key = format!("XDG_{}_DIR", if folder == "Downloads" { "DOWNLOAD".into() } else { folder.to_uppercase() });
    let text = std::fs::read_to_string(home.join(".config/user-dirs.dirs")).unwrap_or_default();
    let set = text.lines().find_map(|l| l.trim().strip_prefix(&key)?.strip_prefix('=')).map(|v| v.trim_matches('"'));
    match set {
        Some(v) if v.starts_with("$HOME/") && v.len() > 6 => home.join(&v[6..]),
        Some(v) if v.starts_with('/') => v.into(),
        _ => home.join(folder),
    }
}

impl Tidy {
    pub fn plan(home: &Path, folder: &str, by: By) -> Result<Tidy, String> {
        let name = FOLDERS.iter().find(|f| f.eq_ignore_ascii_case(folder)).ok_or(format!("I may not sort \"{folder}\"."))?;
        let dir = locate(home, name);
        if dir.canonicalize().ok() == home.canonicalize().ok() {
            return Err(format!("Your {name} folder is your whole home folder, so I leave it alone."));
        }
        let mut moves = Vec::new();
        let mut taken = HashSet::new();
        for f in std::fs::read_dir(&dir).map_err(|e| format!("Could not read {}: {e}", dir.display()))?.flatten() {
            let (path, file) = (f.path(), f.file_name());
            let text = file.to_string_lossy();
            let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            // Only plain files. Hidden ones, shortcuts and running downloads stay where they are.
            let unfinished = matches!(ext.as_str(), "part" | "crdownload" | "tmp" | "download" | "desktop");
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
            if !meta.is_file() || text.starts_with('.') || unfinished {
                continue;
            }
            let sub = match by {
                By::Type => kind(&ext).to_string(),
                By::Month => {
                    let secs = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_secs());
                    linkagent_core::remind::zoned(secs as i64, &jiff::tz::TimeZone::system()).strftime("%Y-%m").to_string()
                }
            };
            let to = dir.join(sub);
            // A file or a link of that name would lead the files somewhere else.
            if std::fs::symlink_metadata(&to).is_ok_and(|m| !m.is_dir()) {
                return Err(format!("{} is in the way.", to.display()));
            }
            let (stem, dot) = (
                path.file_stem().unwrap_or_default().to_string_lossy(),
                path.extension().map(|e| format!(".{}", e.to_string_lossy())),
            );
            let mut target = to.join(&file);
            let mut n = 2;
            while target.exists() || taken.contains(&target) {
                target = to.join(format!("{stem} ({n}){}", dot.as_deref().unwrap_or_default()));
                n += 1;
            }
            taken.insert(target.clone());
            moves.push((path, target));
        }
        match moves.len() {
            0 => Err(format!("There are no loose files to sort in {name}.")),
            n if n > MAX_FILES => Err(format!("{name} has more than {MAX_FILES} loose files. That is too many at once.")),
            _ => Ok(Tidy { folder: name.to_string(), moves }),
        }
    }

    pub fn describe(&self) -> String {
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
        for (_, to) in &self.moves {
            *count
                .entry(to.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned())
                .or_default() += 1;
        }
        let parts: Vec<_> = count.iter().map(|(k, n)| format!("{k} {n}")).collect();
        let n = self.moves.len();
        format!("Sort {n} file{} in {} into folders ({})", if n == 1 { "" } else { "s" }, self.folder, parts.join(", "))
    }

    pub fn run(self, log: &Path) -> Result<String, String> {
        let mut plan = hex(&linkagent_core::random());
        plan.truncate(12);
        let mut out = open_log(log).map_err(|e| format!("Could not open the undo log: {e}"))?;
        let (mut done, mut failed) = (0, 0);
        for (from, to) in self.moves {
            let made = to.parent().map(std::fs::create_dir_all).transpose();
            match made.and_then(|_| rename(&from, &to)) {
                Ok(()) => {
                    done += 1;
                    let line = serde_json::to_string(&Line::Moved { plan: plan.clone(), from: from.clone(), to: to.clone() });
                    if line.map_err(io::Error::from).and_then(|l| writeln!(out, "{l}")).is_err() {
                        // Without a record it could not be undone.
                        let _ = rename(&to, &from);
                        return Err(format!("Could not write the undo log, so I stopped after {} files.", done - 1));
                    }
                }
                Err(_) => failed += 1,
            }
        }
        let _ = out.sync_data();
        let missed = if failed > 0 { format!(" {failed} could not be moved.") } else { String::new() };
        Ok(format!("Sorted {done} files in {}.{missed} Say \"undo\" to put them back.", self.folder))
    }
}

/// Puts back what the last plan moved that was not undone yet.
pub fn undo(log: &Path) -> Result<String, String> {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let mut plans: Vec<(String, Vec<(PathBuf, PathBuf)>)> = Vec::new();
    for l in text.lines().filter_map(|l| serde_json::from_str::<Line>(l).ok()) {
        match l {
            Line::Moved { plan, from, to } => match plans.last_mut() {
                Some((p, m)) if *p == plan => m.push((from, to)),
                _ => plans.push((plan, vec![(from, to)])),
            },
            Line::Undone { undone } => plans.retain(|(p, _)| *p != undone),
        }
    }
    let Some((plan, moves)) = plans.pop() else { return Err("There is nothing to undo.".into()) };
    let total = moves.len();
    let mut done = 0;
    let mut dirs = HashSet::new();
    for (from, to) in moves.iter().rev() {
        done += usize::from(rename(to, from).is_ok());
        dirs.extend(to.parent().map(Path::to_path_buf));
    }
    // Only succeeds for folders that are empty now.
    dirs.iter().for_each(|d| drop(std::fs::remove_dir(d)));
    let line = serde_json::to_string(&Line::Undone { undone: plan }).map_err(|e| e.to_string())?;
    open_log(log).and_then(|mut f| writeln!(f, "{line}")).map_err(|e| format!("Could not write the undo log: {e}"))?;
    Ok(match total - done {
        0 => format!("Put {done} files back."),
        n => format!("Put {done} files back. {n} were moved or renamed since, or something else has their old name."),
    })
}

/// Files in the user's folders with all these words in their names, newest first. "last screenshot" is the
/// newest one this program took.
pub fn find(home: &Path, shots: &Path, words: &str) -> Vec<PathBuf> {
    let split = |s: &str| {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>()
    };
    let want = split(words);
    if want.is_empty() {
        return Vec::new();
    }
    let shot = want.iter().any(|w| w.starts_with("screenshot"));
    let last = want.iter().all(|w| matches!(w.as_str(), "last" | "latest" | "newest" | "screenshot"));
    let mut dirs: Vec<(PathBuf, u8)> =
        if shot && last { vec![(shots.into(), 0)] } else { FOLDERS.iter().map(|f| (locate(home, f), 3)).collect() };
    let (mut hits, mut looked) = (Vec::new(), 0);
    while let Some((dir, deeper)) = dirs.pop() {
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            looked += 1;
            let name = f.file_name().to_string_lossy().to_lowercase();
            // The kind of the entry itself, so links are not followed out of these folders.
            let Ok(kind) = f.file_type() else { continue };
            if looked > 50_000 || name.starts_with('.') {
                continue;
            }
            if kind.is_dir() && deeper > 0 {
                dirs.push((f.path(), deeper - 1));
            } else if kind.is_file() && ((shot && last) || want.iter().all(|w| name.contains(w.as_str()))) {
                let at = f.metadata().and_then(|m| m.modified()).ok();
                hits.push((name == words.to_lowercase(), at, f.path()));
            }
        }
    }
    hits.sort();
    hits.reverse();
    // The full name was given: nothing to choose.
    if hits.first().is_some_and(|h| h.0) && hits.get(1).is_none_or(|h| !h.0) || shot && last {
        hits.truncate(1);
    }
    hits.into_iter().map(|h| h.2).collect()
}

fn open_log(p: &Path) -> io::Result<std::fs::File> {
    std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(p)
}

/// Moves a file only if nothing has the new name, in one step, so nothing is ever overwritten.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let c = |p: &Path| CString::new(p.as_os_str().as_bytes()).map_err(io::Error::other);
    let (a, b) = (c(from)?, c(to)?);
    // SAFETY: both are valid C strings for the duration of the call.
    let r = unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), 1u32) };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_and_undoes() {
        let home = std::env::temp_dir().join(format!("linkagent-test-{}-tidy", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let d = home.join("Downloads");
        std::fs::create_dir_all(d.join("Images")).unwrap();
        for f in ["a.JPG", "b.pdf", "c", ".hidden", "half.iso.part", "Images/a.JPG"] {
            std::fs::write(d.join(f), f).unwrap();
        }
        std::os::unix::fs::symlink("/etc/passwd", d.join("link.txt")).unwrap();
        let log = home.join("undo.jsonl");
        assert!(undo(&log).is_err());
        let t = Tidy::plan(&home, "downloads", By::Type).unwrap();
        assert_eq!(t.describe(), "Sort 3 files in Downloads into folders (Documents 1, Images 1, Other 1)");
        assert!(d.join("a.JPG").exists(), "planning changes nothing");
        assert!(t.run(&log).unwrap().starts_with("Sorted 3 files"));
        let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
        assert_eq!(
            (read("Images/a.JPG").as_str(), read("Images/a (2).JPG").as_str()),
            ("Images/a.JPG", "a.JPG"),
            "nothing overwritten"
        );
        assert!(d.join("half.iso.part").exists() && d.join(".hidden").exists() && d.join("link.txt").exists());
        // Something new took an old name: it stays, and so does the sorted file.
        std::fs::write(d.join("b.pdf"), "new").unwrap();
        assert!(undo(&log).unwrap().starts_with("Put 2 files back. 1 "));
        assert_eq!((read("a.JPG").as_str(), read("b.pdf").as_str(), read("Documents/b.pdf").as_str()), ("a.JPG", "new", "b.pdf"));
        assert!(!d.join("Other").exists() && undo(&log).is_err());
        assert!(Tidy::plan(&home, "../etc", By::Type).is_err());
        assert!(Tidy::plan(&home, "Music", By::Month).is_err());
        std::fs::remove_dir_all(home).unwrap();
    }
}
