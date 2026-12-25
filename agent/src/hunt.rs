//! Finds files by what somebody remembers of them, here and on the phone: "the camera logs I downloaded last Tuesday".
use crate::files::{locate, FOLDERS};
use crate::transfer::size;
use linkagent_core::remind::pretty;
use linkagent_core::seek::{Kind, Query};
use jiff::Zoned;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// A file that was found.
#[derive(Debug, Clone, PartialEq)]
pub struct Thing {
    pub name: String,
    pub size: u64,
    /// When it was changed or came here, in seconds since 1970.
    pub at: i64,
    pub place: Place,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Place {
    Laptop(PathBuf),
    /// Its path below the phone's own storage.
    Phone(String),
}

impl Thing {
    pub fn here(p: &Path) -> Option<Thing> {
        let m = std::fs::metadata(p).ok()?;
        Some(Thing { name: p.file_name()?.to_string_lossy().into_owned(), size: m.len(), at: m.mtime(), place: Place::Laptop(p.into()) })
    }

    /// The name of the folder it is in.
    pub fn folder(&self) -> String {
        let last = |p: &str| p.rsplit('/').nth(1).unwrap_or_default().to_string();
        match &self.place {
            Place::Laptop(p) => p.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy().into_owned(),
            Place::Phone(p) => last(p),
        }
    }

    pub fn on_phone(&self) -> bool {
        matches!(self.place, Place::Phone(_))
    }

    /// To choose between several.
    pub fn label(&self, now: &Zoned) -> String {
        let folder = self.folder();
        let folder = if folder.is_empty() { String::new() } else { format!(", in {folder}") };
        format!("{} ({}{folder}, {})", self.name, size(self.size), pretty(self.at, now))
    }
}

/// No look into folders that hold thousands of files nobody made.
fn boring(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "target" | "__pycache__" | "venv" | "env" | "site-packages" | "build" | "dist" | "vendor")
}

fn sorted(mut l: Vec<(i32, Thing)>, q: &Query) -> Vec<Thing> {
    if q.biggest {
        l.sort_by_key(|(_, t)| std::cmp::Reverse(t.size));
    } else if q.newest {
        l.sort_by_key(|(_, t)| -t.at);
    } else {
        l.sort_by_key(|(n, t)| (-n, -t.at));
        // A file with the exact name makes the rest uninteresting.
        if let Some(best) = l.first().map(|x| x.0) {
            l.retain(|x| x.0 > best - 40);
        }
    }
    l.into_iter().map(|x| x.1).collect()
}

/// In the user's own folders, the best first.
pub fn laptop(home: &Path, data: &Path, q: &Query) -> Vec<Thing> {
    let mut dirs: Vec<(PathBuf, PathBuf, u8)> = match (q.downloads, q.kind) {
        (true, _) => vec![(locate(home, "Downloads"), "Downloads".into(), 4)],
        (_, Some(Kind::Screenshot)) => vec![(data.join("screenshots"), "Screenshots".into(), 0), (locate(home, "Pictures"), "Pictures".into(), 4)],
        _ => FOLDERS.iter().map(|f| (locate(home, f), f.into(), 5)).chain([(data.join("received"), "From the phone".into(), 3)]).collect(),
    };
    let (mut hits, mut looked) = (Vec::new(), 0);
    let mut seen = std::collections::HashSet::new();
    while let Some((dir, shown, deeper)) = dirs.pop() {
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            looked += 1;
            let name = f.file_name().to_string_lossy().into_owned();
            let Ok(kind) = f.file_type() else { continue };
            if looked > 80_000 || boring(&name) {
                continue;
            }
            // Of links only their own kind counts, so nothing leads out of these folders.
            let path = shown.join(&name);
            if kind.is_dir() && deeper > 0 {
                dirs.push((f.path(), path, deeper - 1));
                continue;
            }
            let Ok(m) = f.metadata() else { continue };
            if !kind.is_file() || !seen.insert((m.dev(), m.ino())) {
                continue;
            }
            // What was downloaded can be older than its download.
            let at = if q.downloads { m.ctime().max(m.mtime()) } else { m.mtime() };
            if let Some(n) = q.score(&path.to_string_lossy(), at) {
                hits.push((n, Thing { name, size: m.len(), at, place: Place::Laptop(f.path()) }));
            }
        }
    }
    sorted(hits, q)
}

/// Out of the phone's list of files: time, size and path in each line.
fn listed(text: &str, q: &Query) -> Vec<Thing> {
    let one = |l: &str| {
        let mut w = l.splitn(3, ' ');
        let at: i64 = w.next()?.split('.').next()?.parse().ok()?;
        let (size, path) = (w.next()?.parse().ok()?, w.next()?.trim_end_matches('\r'));
        let inside = q.downloads && !["Download/", "Documents/", "WhatsApp"].iter().any(|d| path.contains(d));
        if inside || path.is_empty() || path.split('/').any(|p| p.starts_with('.') || p == "..") {
            return None;
        }
        let n = q.score(path, at)?;
        Some((n, Thing { name: path.rsplit('/').next()?.to_string(), size, at, place: Place::Phone(path.into()) }))
    };
    sorted(text.lines().filter_map(one).collect(), q)
}

/// On the phone, over its debugging service, which only lets this laptop's key in.
pub fn phone(root: &Path, q: &Query) -> Result<Vec<Thing>, String> {
    // Nothing of the request is part of the command, and the folder with the apps' own files is left out.
    const LIST: &str = "find /sdcard/ -path /sdcard/Android/data -prune -o -path /sdcard/Android/obb -prune -o -type f ! -path '*/.*' -printf '%T@ %s %P\\n' 2>/dev/null";
    let text = crate::mirror::shell(root, LIST)?;
    if text.is_empty() {
        return Err("The phone did not tell me its files. Unlock it and try again.".into());
    }
    Ok(listed(&text, q))
}

/// Copies a file of the phone into the folder `dir`.
pub fn bring(root: &Path, t: &Thing, dir: &Path) -> Result<Thing, String> {
    let Place::Phone(path) = &t.place else { return Ok(t.clone()) };
    std::fs::create_dir_all(dir).map_err(|e| format!("Could not save it: {e}"))?;
    let part = dir.join(format!(".{}.part", linkagent_core::hex(&linkagent_core::random()).get(..12).unwrap_or("file")));
    let r = crate::mirror::pull(root, &format!("/sdcard/{path}"), &part).and_then(|()| crate::transfer::name_it(&part, dir, &t.name));
    let to = match r {
        Ok(p) => p,
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            return Err(e);
        }
    };
    Thing::here(&to).ok_or_else(|| "The file did not arrive.".into())
}

/// The newest files in one of the user's folders, in words, and where that is.
pub fn folder(home: &Path, name: &str, now: &Zoned) -> Result<(String, PathBuf), String> {
    let known = FOLDERS.iter().find(|f| f.eq_ignore_ascii_case(name));
    let dir = if name == "home" { home.to_path_buf() } else { locate(home, known.ok_or("I only look into your own folders.")?) };
    let mut files = Vec::new();
    let mut dirs = 0;
    for f in std::fs::read_dir(&dir).map_err(|e| format!("I cannot look into it: {e}"))?.flatten() {
        if f.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        if f.path().is_dir() { dirs += 1 } else { files.extend(Thing::here(&f.path())) }
    }
    files.sort_by_key(|t| -t.at);
    let count = |n: usize, w: &str| format!("{n} {w}{}", if n == 1 { "" } else { "s" });
    let mut s = format!("{} has {} and {}.", known.unwrap_or(&"Your home folder"), count(files.len(), "file"), count(dirs, "folder"));
    if !files.is_empty() {
        s.push_str(if files.len() > 8 { " The newest:" } else { "" });
        files.iter().take(8).for_each(|t| s.push_str(&format!("\n\u{2022} {} ({}, {})", t.name, size(t.size), pretty(t.at, now))));
    }
    Ok((s, dir))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Query {
        let raw: Vec<&str> = s.split_whitespace().collect();
        let low: Vec<String> = raw.iter().map(|w| w.to_lowercase()).collect();
        linkagent_core::seek::read(&raw, &low.iter().map(String::as_str).collect::<Vec<_>>(), &Zoned::now()).0
    }

    #[test]
    fn on_the_laptop() {
        let d = std::env::temp_dir().join(format!("la-hunt-{}", std::process::id()));
        for p in ["Downloads/logs/camera_front.log", "Downloads/camera.txt", "Documents/My Resume 2026.pdf", "Documents/node_modules/resume.pdf", "Pictures/a.png"] {
            let p = d.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "x").unwrap();
        }
        let names = |s: &str| laptop(&d, &d.join("data"), &q(s)).into_iter().map(|t| t.name).collect::<Vec<_>>();
        assert_eq!(names("camera logs"), ["camera_front.log"]);
        assert_eq!(names("resume"), ["My Resume 2026.pdf"]);
        assert_eq!(names("my cv"), ["My Resume 2026.pdf"]);
        assert_eq!(names("the camera logs I downloaded today"), ["camera_front.log"]);
        assert!(names("the camera logs I downloaded last week").is_empty());
        std::fs::write(d.join("Documents/film notes.txt"), "a longer one").unwrap();
        assert_eq!(names("biggest file")[0], "film notes.txt");
        let (s, p) = folder(&d, "downloads", &Zoned::now()).unwrap();
        assert!(s.starts_with("Downloads has 1 file and 1 folder.\n\u{2022} camera.txt") && p.ends_with("Downloads"), "{s}");
        assert!(folder(&d, "../etc", &Zoned::now()).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn on_the_phone() {
        let text = "1737576292.751999907 100 Download/old.pdf\n1798000000.1 2048 Download/Ticket to Goa.pdf\r\n1798100000.5 5 DCIM/x.jpg\n1798200000.5 5 Android/media/com.whatsapp/WhatsApp/Media/WhatsApp Documents/bill.pdf\nbroken line\n1798300000.0 9 Documents/../../secret.pdf\n";
        let l = listed(text, &q("latest pdf on my phone"));
        assert_eq!(l.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["bill.pdf", "Ticket to Goa.pdf", "old.pdf"]);
        assert!(l[1].on_phone() && l[1].size == 2048 && l[1].folder() == "Download");
        assert_eq!(listed(text, &q("goa ticket"))[0].name, "Ticket to Goa.pdf");
    }
}
