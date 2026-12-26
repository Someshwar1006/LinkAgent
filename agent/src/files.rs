//! Tidying one of the user's own folders into subfolders, with a log that lets it be undone.
//! Files are only ever renamed inside that folder: never deleted, never overwritten, never opened.
use linkagent_core::{hex, Entry};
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

/// Whether opening it only shows it, so that nothing runs.
pub fn only_shows(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(kind(&ext), "Images" | "Videos" | "Audio" | "Documents") || matches!(ext.as_str(), "log" | "json" | "xml" | "yaml" | "yml" | "toml" | "ini" | "conf" | "srt" | "ics" | "vcf")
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

/// Instead of a path: the newest LinkAgent for the phone.
pub const APP: &str = "linkagent:app";

/// The version of that app, as tools/build-app.sh wrote it down.
pub fn app(root: &Path) -> u64 {
    std::fs::read_to_string(root.join("bin/linkagent.apk.version")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

/// Which of the laptop's files a phone may see: the user's own, but nothing hidden, and of LinkAgent itself only what
/// phones have sent.
#[derive(Clone)]
pub struct Shelf {
    pub home: PathBuf,
    /// LinkAgent's own folder.
    pub root: PathBuf,
    /// Where drives show up.
    pub drives: Vec<PathBuf>,
}

/// Room for JSON in one message.
const MAX_LIST: usize = 55_000;
const MAX_DEEP: usize = 20_000;

pub fn entry(p: &Path, name: String, m: &std::fs::Metadata) -> Entry {
    let at = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
    Entry { name, path: p.to_string_lossy().into_owned(), dir: m.is_dir(), size: if m.is_dir() { 0 } else { m.len() }, at }
}

/// What somebody would call that drive.
fn drive_name(p: &Path) -> String {
    let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let id = name.len() >= 8 && name.contains(|c: char| c.is_ascii_digit()) && name.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    match crate::alerts::space(p).filter(|_| id) {
        Some((_, all)) => format!("Drive, {}", crate::transfer::size(all).replace(".0 ", " ")),
        None => name,
    }
}

/// A drive that something can be saved on.
pub struct Room {
    pub name: String,
    pub free: u64,
    /// Where downloads go there.
    pub dir: PathBuf,
}

impl Shelf {
    /// The laptop's own Downloads and every connected drive that lets itself be written to, the one with the most room first.
    pub fn rooms(&self) -> Vec<Room> {
        use std::os::unix::fs::MetadataExt;
        let free = |p: &Path| crate::alerts::space(p).map_or(0, |s| s.0);
        let own = locate(&self.home, "Downloads");
        let mut l = vec![Room { name: "this laptop".into(), free: free(&own), dir: own }];
        for d in &self.drives {
            let Ok(base) = std::fs::metadata(d) else { continue };
            for p in std::fs::read_dir(d).into_iter().flatten().flatten().map(|f| f.path()) {
                let c = std::ffi::CString::new(p.as_os_str().as_encoded_bytes()).unwrap_or_default();
                // SAFETY: a valid path.
                let open = unsafe { libc::access(c.as_ptr(), libc::W_OK) } == 0;
                if open && p.is_dir() && std::fs::metadata(&p).is_ok_and(|m| m.dev() != base.dev()) {
                    l.push(Room { name: drive_name(&p), free: free(&p), dir: p.join("Downloads") });
                }
            }
        }
        l.sort_by_key(|r| std::cmp::Reverse(r.free));
        l
    }

    pub fn new(root: &Path) -> Shelf {
        let user = std::env::var("USER").unwrap_or_default();
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        Shelf { home, root: root.into(), drives: vec![Path::new("/run/media").join(&user), Path::new("/media").join(&user), "/mnt".into()] }
    }

    fn received(&self) -> PathBuf {
        self.root.join("data/received")
    }

    pub fn places(&self) -> Vec<Entry> {
        let mut l = Vec::new();
        let mut add = |p: PathBuf, name: String| {
            if let Ok(m) = std::fs::metadata(&p) {
                if m.is_dir() {
                    l.push(entry(&p, name, &m));
                }
            }
        };
        for f in FOLDERS {
            add(locate(&self.home, f), f.into());
        }
        add(self.home.clone(), "Home".into());
        add(self.received(), "From the phone".into());
        for d in &self.drives {
            for f in std::fs::read_dir(d).into_iter().flatten().flatten() {
                add(f.path(), drive_name(&f.path()));
            }
        }
        l
    }

    /// The real place of a path from a phone, if it may look there.
    pub fn check(&self, path: &str) -> Result<PathBuf, String> {
        let no = || "That folder is not open to the phone.".to_string();
        // Links are followed first, so that they lead to nothing that is not open itself.
        let p = Path::new(path).canonicalize().map_err(|_| "That is no longer there.".to_string())?;
        let real = |p: &Path| p.canonicalize().ok();
        let inside = |top: &Path| {
            let rest = p.strip_prefix(real(top)?).ok()?;
            (!rest.components().any(|c| c.as_os_str().as_encoded_bytes().starts_with(b"."))).then_some(())
        };
        if inside(&self.received()).is_some() {
            return Ok(p);
        }
        if real(&self.root).into_iter().chain(crate::paths::workshop(&self.root)).any(|r| p.starts_with(r)) {
            return Err(no());
        }
        let drive = self.drives.iter().any(|d| inside(d).is_some() && real(d).is_some_and(|d| d != p));
        let own = FOLDERS.iter().any(|f| inside(&locate(&self.home, f)).is_some());
        if inside(&self.home).is_some() || own || drive {
            Ok(p)
        } else {
            Err(no())
        }
    }

    /// As many entries as fit into one answer, and whether there are more.
    fn page(l: &[Entry], from: usize) -> (Vec<Entry>, bool) {
        let mut room = MAX_LIST;
        let page: Vec<Entry> = l.iter().skip(from).take_while(|e| {
            let n = serde_json::to_vec(e).map_or(0, |v| v.len() + 1);
            let fits = n <= room;
            room = room.saturating_sub(n);
            fits
        }).cloned().collect();
        let more = from + page.len() < l.len();
        (page, more)
    }

    /// Name, the folder above, and what is inside: folders first, then the newest files. With `deep` every file below it.
    pub fn list(&self, path: &str, from: usize, deep: bool) -> Result<(String, Option<String>, Vec<Entry>, bool), String> {
        if path.is_empty() {
            return Ok(("Laptop".into(), None, self.places(), false));
        }
        if path == crate::films::LIST {
            let l = crate::films::all(self);
            let (page, more) = Self::page(&l, from);
            return Ok(("Videos".into(), None, page, more));
        }
        let top = self.check(path)?;
        let mut l = Vec::new();
        let mut dirs = vec![top.clone()];
        while let Some(d) = dirs.pop() {
            let read = std::fs::read_dir(&d);
            if d == top {
                if let Err(e) = &read {
                    return Err(format!("The laptop could not open that folder: {e}"));
                }
            }
            for f in read.into_iter().flatten().flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                let p = f.path();
                if name.starts_with('.') || p == self.root || crate::paths::workshop(&self.root).is_some_and(|w| p == w) {
                    continue;
                }
                let Ok(m) = f.metadata() else { continue };
                // A link shows as what it leads to, if that is open, too.
                let m = if m.is_symlink() {
                    match self.check(&p.to_string_lossy()).ok().and_then(|p| std::fs::metadata(p).ok()) {
                        Some(m) if !deep => m,
                        _ => continue,
                    }
                } else {
                    m
                };
                if deep && m.is_dir() {
                    dirs.push(p);
                } else if m.is_dir() || m.is_file() {
                    let name = if deep { p.strip_prefix(&top).unwrap_or(&p).to_string_lossy().into_owned() } else { name };
                    l.push(entry(&p, name, &m));
                }
                if l.len() > MAX_DEEP {
                    return Err("There are too many files in that folder.".into());
                }
            }
        }
        if deep {
            l.sort_by(|a, b| a.name.cmp(&b.name));
        } else {
            l.sort_by_cached_key(|e| (!e.dir, if e.dir { 0 } else { -e.at }, e.name.to_lowercase()));
        }
        let (page, more) = Self::page(&l, from);
        let up = top.parent().map(|p| p.to_string_lossy().into_owned()).filter(|p| self.check(p).is_ok());
        let name = self.places().into_iter().find(|e| Path::new(&e.path).canonicalize().is_ok_and(|p| p == top)).map(|e| e.name);
        Ok((name.unwrap_or_else(|| top.file_name().unwrap_or_default().to_string_lossy().into_owned()), up, page, more))
    }

    /// A file the phone wants to have.
    pub fn open(&self, path: &str) -> Result<(std::fs::File, String, u64), String> {
        if let Some(film) = path.strip_prefix(crate::films::STILL) {
            let (f, size) = crate::transfer::open(&crate::films::still(self, film)?)?;
            return Ok((f, "still.jpg".into(), size));
        }
        let p = self.check(path)?;
        let (f, size) = crate::transfer::open(&p)?;
        Ok((f, crate::transfer::safe(&p.file_name().unwrap_or_default().to_string_lossy()), size))
    }

    /// A file that may be opened on the laptop from far: nothing that runs.
    pub fn show(&self, path: &str) -> Result<PathBuf, String> {
        let p = self.check(path)?;
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        match kind(&ext) {
            "Images" | "Videos" | "Audio" | "Documents" if p.is_file() => Ok(p),
            _ => Err("I only open films, music, pictures and documents.".into()),
        }
    }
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
    fn what_a_phone_may_see() {
        let top = std::env::temp_dir().join(format!("linkagent-test-{}-shelf", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (home, drive) = (top.join("home"), top.join("media/STICK"));
        let root = drive.join("LinkAgent");
        for d in [home.join("Downloads/Series/S1"), home.join(".ssh"), root.join("data/received"), root.join("keys")] {
            std::fs::create_dir_all(d).unwrap();
        }
        for f in ["home/.ssh/id", "home/Downloads/a.mkv", "home/Downloads/run.sh", "home/Downloads/Series/S1/e1.mkv", "secret"] {
            std::fs::write(top.join(f), "x").unwrap();
        }
        std::fs::write(root.join("data/received/b.jpg"), "x").unwrap();
        std::os::unix::fs::symlink(top.join("secret"), home.join("Downloads/link")).unwrap();
        std::os::unix::fs::symlink(home.join(".ssh"), home.join("Downloads/keys")).unwrap();
        let s = Shelf { home: home.clone(), root: root.clone(), drives: vec![top.join("media")] };
        // It lives in the home folder, and is built on the drive.
        let lives = home.join("LinkAgent");
        std::fs::create_dir_all(&lives).unwrap();
        std::os::unix::fs::symlink(&root, lives.join("source")).unwrap();
        let moved = Shelf { home: home.clone(), root: lives.clone(), drives: vec![top.join("media")] };
        for bad in [root.join("keys"), root.clone(), lives.clone(), lives.join("source/keys")] {
            assert!(moved.check(&bad.to_string_lossy()).is_err(), "{}", bad.display());
        }
        assert!(moved.list(&drive.to_string_lossy(), 0, false).unwrap().2.is_empty());
        std::fs::remove_dir_all(&lives).unwrap();
        let at = |p: PathBuf| p.to_string_lossy().into_owned();
        let names = |p: PathBuf, deep| s.list(&at(p), 0, deep).unwrap().2.into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!(s.list("", 0, false).unwrap().2.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Downloads", "Home", "From the phone", "STICK"]);
        let mut l = names(home.join("Downloads"), false);
        assert_eq!(l.remove(0), "Series", "folders first");
        l.sort();
        assert_eq!(l, ["a.mkv", "run.sh"], "links that lead elsewhere do not show");
        assert_eq!(names(home.join("Downloads"), true), ["Series/S1/e1.mkv", "a.mkv", "run.sh"]);
        assert!(names(drive.clone(), false).is_empty(), "LinkAgent's own folder does not show");
        for bad in [home.join(".ssh"), home.join("Downloads/keys/id"), home.join("Downloads/../.ssh/id"), root.join("keys"), root.clone(), top.join("secret"), "/etc/passwd".into(), top.join("media")] {
            assert!(s.check(&at(bad.clone())).is_err(), "{}", bad.display());
        }
        assert_eq!(s.open(&at(root.join("data/received/b.jpg"))).unwrap().2, 1);
        assert!(s.show(&at(home.join("Downloads/a.mkv"))).is_ok() && s.show(&at(home.join("Downloads/run.sh"))).is_err());
        assert_eq!(s.list(&at(home.join("Downloads/Series")), 0, false).unwrap().1, Some(at(home.join("Downloads"))));
        assert_eq!(s.list(&at(home), 0, false).unwrap().1, None);
        std::fs::remove_dir_all(top).unwrap();
    }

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
