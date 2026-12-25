//! Files to and from a phone, in parts over the encrypted local connection.
//! What a phone sends lands in data/received, under a name of its own: nothing is overwritten or opened.
use linkagent_core::{base64, hex, random, unbase64, Offer, MAX_FILE, PART};
use std::fs::{File, TryLockError};
use std::io::{self, Write};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

const PHOTOS: &str = "photos";
const OFFER_FOR: i64 = 3600;
const UPLOAD_FOR: i64 = 600;
/// What was not finished is kept for so many seconds, so that it can go on.
const KEEP: u64 = 2 * 86400;
/// This much stays free.
const ROOM: u64 = 300_000_000;
const MAX_OFFERS: usize = 20;
const MAX_UPLOADS: usize = 4;

struct Offered {
    offer: Offer,
    device: String,
    /// Kept open, so what is sent is what was offered even if something else takes its name.
    file: File,
    until: i64,
}

struct Upload {
    device: String,
    id: String,
    size: u64,
    at: u64,
    file: File,
    part: PathBuf,
    until: i64,
}

impl Drop for Upload {
    fn drop(&mut self) {
        // Already renamed if it was complete.
        let _ = std::fs::remove_file(&self.part);
    }
}

pub struct Transfers {
    dir: PathBuf,
    offers: Vec<Offered>,
    uploads: Vec<Upload>,
}

pub fn size(n: u64) -> String {
    match n {
        0..1_000 => format!("{n} bytes"),
        1_000..1_000_000 => format!("{} kB", n.div_ceil(1000)),
        1_000_000..1_000_000_000 => format!("{:.1} MB", n as f64 / 1e6),
        _ => format!("{:.1} GB", n as f64 / 1e9),
    }
}

/// Opens a file for sending, if it is a plain file of an allowed size.
pub fn open(p: &Path) -> Result<(File, u64), String> {
    let name = p.file_name().unwrap_or_default().to_string_lossy();
    // Not blocking, so that a named pipe cannot hang the agent.
    let f = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(p).map_err(|e| format!("{name}: {e}"))?;
    let m = f.metadata().map_err(|e| format!("{name}: {e}"))?;
    if !m.is_file() {
        return Err(format!("{name} is not a file."));
    }
    Ok((f, m.len()))
}

/// Where a file that a phone sends is collected. Another try with the same id finds what is there already.
fn part(dir: &Path, device: &str, id: &str) -> Option<PathBuf> {
    let plain = |s: &str| (8..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    (plain(device) && plain(id)).then(|| dir.join(format!(".part-{device}-{id}")))
}

/// Opens it to go on. Also says how much is there.
pub fn begin(dir: &Path, device: &str, id: &str, size: u64) -> Result<(File, u64, PathBuf), String> {
    let part = part(dir, device, id).ok_or("That file has no valid id.")?;
    let io = |e: io::Error| format!("The laptop could not save the file: {e}");
    std::fs::create_dir_all(dir).map_err(io)?;
    let file = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).custom_flags(libc::O_NOFOLLOW).open(&part).map_err(io)?;
    match file.try_lock() {
        Ok(()) => {}
        // The connection that was lost has not ended here yet.
        Err(TryLockError::WouldBlock) => return Err("The laptop is still busy with this file. Try again in a moment.".into()),
        Err(TryLockError::Error(e)) => return Err(io(e)),
    }
    let mut have = file.metadata().map_err(io)?.len();
    if have > size {
        file.set_len(0).map_err(io)?;
        have = 0;
    }
    if let Some((free, _)) = crate::alerts::space(dir).filter(|(free, _)| size - have + ROOM > *free) {
        if have == 0 {
            let _ = std::fs::remove_file(&part);
        }
        return Err(format!("The laptop has not enough room for {}. {} are free.", self::size(size), self::size(free)));
    }
    Ok((file, have, part))
}

/// Gives a complete file its name. Nothing is overwritten.
pub fn name_it(part: &Path, dir: &Path, name: &str) -> Result<PathBuf, String> {
    let io = |e: io::Error| format!("The laptop could not save the file: {e}");
    std::fs::create_dir_all(dir).map_err(io)?;
    let name = safe(name);
    let (stem, ext) = name.rsplit_once('.').map_or((name.as_str(), String::new()), |(s, e)| (s, format!(".{e}")));
    for n in 1..1000 {
        let to = dir.join(if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") });
        match crate::files::rename(part, &to) {
            Ok(()) => return Ok(to),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io(e)),
        }
    }
    Err("There are too many files with that name.".into())
}

/// The folder in which a file lands.
pub fn place(dir: &Path, kind: &str, folder: &str) -> PathBuf {
    if kind == "photo" {
        return dir.join(PHOTOS);
    }
    folder.split('/').filter(|f| !f.trim().is_empty()).take(12).fold(dir.into(), |d, f| d.join(safe(f)))
}

/// Only the last part of a name, without anything that hides the file or confuses a terminal.
pub fn safe(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().filter(|c| !c.is_control()).collect();
    let mut clean = clean.trim_start_matches(['.', ' ', '-']).trim_end().to_string();
    if clean.len() > 150 {
        // Keep the ending, which says what kind of file it is.
        let ext = clean.rsplit_once('.').map(|(_, e)| format!(".{e}")).filter(|e| e.len() < 12).unwrap_or_default();
        let mut n = 150 - ext.len();
        while !clean.is_char_boundary(n) {
            n -= 1;
        }
        clean = format!("{}{ext}", &clean[..n]);
    }
    if clean.is_empty() {
        "file".into()
    } else {
        clean
    }
}

impl Transfers {
    pub fn new(dir: PathBuf) -> Transfers {
        // Left over if the agent was killed in the middle.
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let name = f.file_name().to_string_lossy().into_owned();
            let old = || f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t.as_secs() > KEEP));
            if name.starts_with(".upload-") || (name.starts_with(".part-") && old()) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        Transfers { dir, offers: Vec::new(), uploads: Vec::new() }
    }

    fn tidy(&mut self, now: i64) {
        self.offers.retain(|o| o.until > now);
        self.uploads.retain(|u| u.until > now);
    }

    pub fn offer(&mut self, device: &str, path: &Path, ready: bool, now: i64) -> Result<Offer, String> {
        self.tidy(now);
        let (file, size) = open(path)?;
        let mut id = hex(&random());
        id.truncate(32);
        let offer = Offer { id, name: safe(&path.file_name().unwrap_or_default().to_string_lossy()), size, ready };
        if self.offers.len() >= MAX_OFFERS {
            self.offers.remove(0);
        }
        self.offers.push(Offered { offer: offer.clone(), device: device.into(), file, until: now + OFFER_FOR });
        Ok(offer)
    }

    pub fn offers(&mut self, device: &str, now: i64) -> Vec<Offer> {
        self.tidy(now);
        self.offers.iter().filter(|o| o.device == device).map(|o| o.offer.clone()).collect()
    }

    pub fn get(&mut self, device: &str, id: &str, at: u64, now: i64) -> Result<String, String> {
        self.tidy(now);
        let o = self.offers.iter().find(|o| o.device == device && o.offer.id == id);
        let o = o.ok_or("That file is no longer offered. Ask for it again.")?;
        let mut b = vec![0; o.offer.size.saturating_sub(at).min(PART as u64) as usize];
        o.file.read_exact_at(&mut b, at).map_err(|_| "The file changed while it was being sent.")?;
        Ok(base64(&b))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// An offered file, to be sent in one go.
    pub fn pull(&mut self, device: &str, id: &str, now: i64) -> Result<(File, String, u64), String> {
        self.tidy(now);
        let o = self.offers.iter_mut().find(|o| o.device == device && o.offer.id == id);
        let o = o.ok_or("That file is no longer offered. Ask for it again.")?;
        // Large files take their time.
        o.until = now + OFFER_FOR;
        Ok((o.file.try_clone().map_err(|e| e.to_string())?, o.offer.name.clone(), o.offer.size))
    }

    /// The phone gave up on a file it was sending.
    pub fn forget(&self, device: &str, id: &str) {
        if let Some(p) = part(&self.dir, device, id) {
            let _ = std::fs::remove_file(p);
        }
    }

    /// Returns the file's name if it was offered to that phone.
    pub fn take(&mut self, device: &str, id: &str) -> Option<String> {
        let i = self.offers.iter().position(|o| o.device == device && o.offer.id == id)?;
        Some(self.offers.remove(i).offer.name)
    }

    /// Adds one part. Returns where the file is once it is complete.
    #[allow(clippy::too_many_arguments)]
    /// The newest pictures the phone sent by itself, newest first.
    pub fn photos(&self, most: usize) -> Vec<PathBuf> {
        let list = std::fs::read_dir(self.dir.join(PHOTOS)).into_iter().flatten().flatten();
        let mut v: Vec<_> = list
            .filter(|f| !f.file_name().to_string_lossy().starts_with('.'))
            .filter_map(|f| Some((f.metadata().ok().filter(|m| m.is_file())?.modified().ok()?, f.path())))
            .collect();
        v.sort_by(|a, b| b.cmp(a));
        v.into_iter().take(most).map(|p| p.1).collect()
    }

    /// Takes part of a file. Returns its path once it is complete. A [photo] goes to a folder of its own.
    #[allow(clippy::too_many_arguments)]
    pub fn put_as(
        &mut self,
        photo: bool,
        device: &str,
        id: &str,
        name: &str,
        size: u64,
        at: u64,
        data: &str,
        now: i64,
    ) -> Result<Option<PathBuf>, String> {
        self.tidy(now);
        let dir = if photo { self.dir.join(PHOTOS) } else { self.dir.clone() };
        let io = |e: io::Error| format!("The laptop could not save the file: {e}");
        if size > MAX_FILE {
            return Err(format!("The file has {}. The limit is {}.", self::size(size), self::size(MAX_FILE)));
        }
        let old = self.uploads.iter().position(|u| u.device == device && u.id == id);
        let mut u = match (old, at) {
            (Some(i), 1..) => self.uploads.remove(i),
            (None, 1..) => return Err("The laptop lost track of this file. Send it again.".into()),
            (old, 0) => {
                old.map(|i| self.uploads.remove(i));
                if self.uploads.len() >= MAX_UPLOADS {
                    return Err("Too many files at once. Try again when the others are done.".into());
                }
                std::fs::create_dir_all(&dir).map_err(io)?;
                let part = self.dir.join(format!(".upload-{}", &hex(&random())[..16]));
                let file = std::fs::OpenOptions::new().create_new(true).write(true).mode(0o600).open(&part).map_err(io)?;
                Upload { device: device.into(), id: id.into(), size, at: 0, file, part, until: 0 }
            }
        };
        let b = unbase64(data).map_err(|e| e.to_string())?;
        let end = at.saturating_add(b.len() as u64);
        if u.at != at || u.size != size || end > size || (b.is_empty() && size > 0) {
            return Err("The parts of the file do not fit together. Send it again.".into());
        }
        u.file.write_all(&b).map_err(io)?;
        u.at = end;
        u.until = now + UPLOAD_FOR;
        if end < size {
            self.uploads.push(u);
            return Ok(None);
        }
        u.file.sync_data().map_err(io)?;
        name_it(&u.part, &dir, name).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Transfers {
        #[allow(clippy::too_many_arguments)]
        fn put(&mut self, d: &str, id: &str, name: &str, size: u64, at: u64, data: &str, now: i64) -> Result<Option<PathBuf>, String> {
            self.put_as(false, d, id, name, size, at, data, now)
        }
    }

    #[test]
    fn photos_have_their_own_folder() {
        let dir = std::env::temp_dir().join(format!("linkagent-test-{}-photos", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut t = Transfers::new(dir.clone());
        assert!(t.photos(3).is_empty());
        let b = base64(b"abc");
        assert_eq!(t.put_as(true, "p", "1", "a.jpg", 3, 0, &b, 0), Ok(Some(dir.join("photos/a.jpg"))));
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(t.put_as(true, "p", "2", "../b.jpg", 3, 0, &b, 0), Ok(Some(dir.join("photos/b.jpg"))));
        assert_eq!(t.photos(1), [dir.join("photos/b.jpg")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn goes_on_where_it_stopped() {
        let dir = std::env::temp_dir().join(format!("linkagent-test-{}-part", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let id = "0a1b2c3d-1111";
        let (mut f, at, p) = begin(&dir, "device01", id, 6).unwrap();
        f.write_all(b"abc").unwrap();
        assert_eq!(at, 0);
        assert!(begin(&dir, "device01", id, 6).unwrap_err().contains("still busy"));
        drop(f);
        assert_eq!(begin(&dir, "device01", id, 6).unwrap().1, 3);
        assert_eq!(begin(&dir, "device02", id, 6).unwrap().1, 0, "another phone has its own");
        assert_eq!(begin(&dir, "device01", id, 2).unwrap().1, 0, "another file with that id");
        assert!(begin(&dir, "device01", "../../evil-id", 2).is_err());
        assert!(begin(&dir, "device01", "0a1b2c3d-2222", 1 << 60).unwrap_err().contains("not enough room"));
        // Not thrown away by a restart of the agent.
        let t = Transfers::new(dir.clone());
        assert!(p.exists());
        t.forget("device01", id);
        assert!(!p.exists());
        assert_eq!(place(&dir, "", "Trip/../.ssh//Day 1"), dir.join("Trip/file/ssh/Day 1"));
        assert_eq!(place(&dir, "photo", "x"), dir.join("photos"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_and_parts() {
        for (bad, good) in
            [("../../.bashrc", "bashrc"), ("a/b\\c.txt", "c.txt"), ("", "file"), ("..", "file"), ("x\n\u{1b}y.pdf", "xy.pdf")]
        {
            assert_eq!(safe(bad), good);
        }
        let long = safe(&("é".repeat(200) + ".pdf"));
        assert!(long.len() <= 150 && long.ends_with("é.pdf"));

        let dir = std::env::temp_dir().join(format!("linkagent-test-{}-files", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(".upload-old"), "x").unwrap();
        let mut t = Transfers::new(dir.clone());
        let b = base64(b"abc");
        assert_eq!(t.put("p", "1", "a.txt", 6, 0, &b, 0), Ok(None));
        assert!(t.put("other", "1", "a.txt", 6, 3, &b, 0).is_err(), "another phone cannot continue it");
        assert_eq!(t.put("p", "1", "a.txt", 6, 3, &b, 0), Ok(Some(dir.join("a.txt"))));
        assert_eq!(t.put("p", "2", "a.txt", 3, 0, &b, 0), Ok(Some(dir.join("a (2).txt"))));
        assert_eq!(std::fs::read_to_string(dir.join("a.txt")).unwrap(), "abcabc");
        assert!(t.put("p", "3", "b", 2, 0, &b, 0).is_err(), "more than announced");
        assert!(t.put("p", "4", "b", MAX_FILE + 1, 0, &b, 0).is_err());
        assert_eq!(t.put("p", "5", "b", 6, 0, &b, 0), Ok(None));
        assert!(t.put("p", "5", "b", 6, 3, &b, UPLOAD_FOR).is_err(), "too late");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2, "no leftovers");

        let o = t.offer("p", &dir.join("a.txt"), true, 0).unwrap();
        assert!(t.get("other", &o.id, 0, 0).is_err() && t.offers("other", 0).is_empty());
        assert_eq!(t.get("p", &o.id, 2, 0).unwrap(), base64(b"cabc"));
        assert!(t.get("p", &o.id, 0, OFFER_FOR).is_err());
        assert!(t.offer("p", &dir, true, 0).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
