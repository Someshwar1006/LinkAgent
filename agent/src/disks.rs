//! KDE Partition Manager at work. It writes the step it is on into the title of its window, and the kernel counts what goes
//! through the drive. Both are only read: nothing here ever touches a drive.
use crate::transfer::size;
use linkagent_core::chat::{Phase, Report};
use std::path::Path;

pub const FROM: &str = "Partition Manager";
/// The kernel keeps fifteen letters of a program's name.
pub const COMM: &str = "partitionmanage";
const SHOW: i64 = 3600;

/// What the title says while something is done: "13% - Move partition ‘/dev/sda5’ to the right by 1.00 MiB - — KDE Partition Manager".
fn step(title: &str) -> Option<(u8, &str)> {
    let (percent, rest) = title.split_once("% - ")?;
    let rest = rest.rsplit_once(" — ").map_or(rest, |x| x.0);
    Some((percent.parse().ok()?, rest.trim_end_matches([' ', '-'])))
}

/// Whether it is changing a drive right now. Without power in the middle of that, everything on the partition can be lost.
pub fn working(titles: &[String]) -> bool {
    titles.iter().filter_map(|t| step(t)).any(|(_, s)| end(s).is_none())
}

/// How it ended, if that is what the title says.
fn end(step: &str) -> Option<bool> {
    let s = step.to_lowercase();
    if s.contains("successfully finished") {
        Some(true)
    } else {
        (s.contains("aborted") || s.contains("errors while") || s.contains("cancelled") || s.contains("canceled")).then_some(false)
    }
}

/// The partition that is moved or copied as a whole. Other steps do not say how much there is to do.
fn whole(step: &str) -> Option<&str> {
    let at = ["Move ", "Copy "].iter().any(|w| step.starts_with(w)).then(|| step.find("/dev/"))?? + 5;
    let s = &step[at..];
    Some(&s[..s.find(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_').unwrap_or(s.len())]).filter(|s| !s.is_empty())
}

fn number(p: &Path, at: usize) -> Option<u64> {
    std::fs::read_to_string(p).ok()?.split_whitespace().nth(at)?.parse().ok()
}

/// How large a partition is, and how much was read from its drive past all partitions, which is how Partition Manager does it.
fn drive(sys: &Path, part: &str) -> Option<(u64, u64)> {
    let p = sys.join("class/block").join(part).canonicalize().ok()?;
    let disk = p.parent().filter(|d| d.join("stat").is_file() && p.join("partition").is_file())?;
    let parts = std::fs::read_dir(disk).ok()?.flatten().filter(|d| d.path().join("partition").is_file());
    let theirs: u64 = parts.filter_map(|d| number(&d.path().join("stat"), 2)).sum();
    Some((number(&p.join("size"), 0)? * 512, number(&disk.join("stat"), 2)?.saturating_sub(theirs) * 512))
}

struct Work {
    step: String,
    /// What had been read when it began. Nothing if it had begun before the first look.
    from: Option<u64>,
    last: Option<(u64, f64)>,
    pace: f64,
    text: String,
    percent: Option<u8>,
    at: i64,
}

#[derive(Default)]
pub struct Disks {
    work: Option<Work>,
    over: Option<Report>,
    /// It was seen without any work, so that the beginning of the next one is known.
    idle: bool,
}

impl Disks {
    pub fn busy(&self) -> bool {
        self.work.is_some()
    }

    /// One look. `titles` are those of its windows, and nothing if the program is not there. `up` counts seconds.
    /// Says whether anything changed, and how it went if it is over now.
    pub fn look(&mut self, titles: &[String], sys: &Path, now: i64, up: f64) -> (bool, Option<(bool, String)>) {
        let old = self.over.take_if(|o| now - o.at > SHOW).is_some();
        let Some((_, s)) = titles.iter().find_map(|t| step(t)) else {
            self.idle = !titles.is_empty();
            let Some(w) = self.work.take() else { return (old, None) };
            // Closed, or back at its list of drives, without a word about how it went.
            self.over = Some(Report { from: FROM.into(), task: w.step, text: "Ended".into(), phase: Phase::Done, percent: None, at: now });
            return (true, None);
        };
        if let Some(ok) = end(s) {
            self.idle = true;
            let Some(w) = self.work.take() else { return (old, None) };
            let text = if ok { "All steps are done" } else { "It stopped before the end. Look at Partition Manager on the laptop" };
            let phase = if ok { Phase::Done } else { Phase::Failed };
            self.over = Some(Report { from: FROM.into(), task: w.step.clone(), text: text.into(), phase, percent: None, at: now });
            return (true, Some((ok, w.step)));
        }
        let task: String = s.replace(['‘', '’', '\''], "").replace("/dev/", "").chars().take(100).collect();
        let got = whole(s).and_then(|p| drive(sys, p));
        let new = self.work.as_ref().is_none_or(|w| w.step != task);
        if new {
            let known = self.idle || self.work.is_some();
            self.work = Some(Work { step: task, from: got.filter(|_| known).map(|g| g.1), last: None, pace: 0.0, text: String::new(), percent: None, at: now });
            (self.idle, self.over) = (false, None);
        }
        let w = self.work.as_mut().expect("it was just set");
        let (text, percent) = w.say(got, up);
        let changed = new || text != w.text || percent != w.percent;
        if changed {
            (w.text, w.percent, w.at) = (text, percent, now);
        }
        (changed || old, None)
    }

    pub fn list(&self) -> Option<Report> {
        let live = self.work.as_ref().map(|w| Report { from: FROM.into(), task: w.step.clone(), text: w.text.clone(), phase: Phase::Running, percent: w.percent, at: w.at });
        live.or_else(|| self.over.clone())
    }
}

impl Work {
    fn say(&mut self, got: Option<(u64, u64)>, up: f64) -> (String, Option<u8>) {
        let Some((total, read)) = got.filter(|g| g.0 > 0) else { return ("At work".into(), None) };
        if let Some((was, at)) = self.last.filter(|l| up > l.1) {
            let pace = read.saturating_sub(was) as f64 / (up - at);
            self.pace = if self.pace > 0.0 { self.pace * 0.7 + pace * 0.3 } else { pace };
        }
        self.last = Some((read, up));
        let quick = if self.pace > 1e5 { format!("{} per second", size(self.pace as u64)) } else { "At work".into() };
        let Some(from) = self.from else { return (quick, None) };
        let done = read.saturating_sub(from);
        // Some file systems are copied by a program of their own, which does not read past the partitions. And more than there is, is wrong.
        if done < total / 500 || done > total + total / 50 {
            return (quick, None);
        }
        let left = total.saturating_sub(done);
        let time = if self.pace > 1e5 && left > 0 { format!(", {} left", crate::jobs::left((left as f64 / self.pace) as u64)) } else { String::new() };
        (format!("{} of {}{time}", size(done.min(total)), size(total)), Some((done as f64 * 100.0 / total as f64).min(99.0) as u8))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOVE: &str = "13% - Move partition ‘/dev/sda5’ to the right by 1.00 MiB - — KDE Partition Manager";

    #[test]
    fn titles() {
        assert_eq!(step(MOVE), Some((13, "Move partition ‘/dev/sda5’ to the right by 1.00 MiB")));
        assert_eq!(step("Move partition ‘/dev/sda5’ to the right by 1.00 MiB — KDE Partition Manager"), None);
        assert_eq!(step("KDE Partition Manager"), None);
        assert!(working(&[MOVE.into()]) && !working(&["KDE Partition Manager".into(), "100% - All operations successfully finished. — KDE Partition Manager".into()]));
        assert_eq!(whole("Move partition ‘/dev/nvme0n1p5’ to the right"), Some("nvme0n1p5"));
        assert_eq!(whole("Copy partition ‘/dev/sda1’ (3 GiB, ext4) to ‘/dev/sdb’"), Some("sda1"));
        assert_eq!(whole("Create a new partition on ‘/dev/sda’"), None);
    }

    #[test]
    fn a_move() {
        let d = std::env::temp_dir().join(format!("linkagent-disks-{}", std::process::id()));
        let part = d.join("devices/sda/sda5");
        std::fs::create_dir_all(&part).unwrap();
        std::fs::create_dir_all(d.join("class/block")).unwrap();
        let _ = std::os::unix::fs::symlink(&part, d.join("class/block/sda5"));
        let set = |p: &str, s: String| std::fs::write(d.join("devices/sda").join(p), s).unwrap();
        set("sda5/partition", "5".into());
        // 100 GB, and 2 GB that somebody read from a file on it.
        set("sda5/size", (100_000_000_000u64 / 512).to_string());
        let gb = |n: u64| n * 1_000_000_000 / 512;
        set("sda5/stat", format!("1 0 {} 0 0 0 0", gb(2)));
        let read = |n: u64| set("stat", format!("1 0 {} 0 0 0 0", gb(n + 2)));
        let t = |s: &str| vec![s.to_string()];
        let mut x = Disks::default();
        read(7);
        assert_eq!(x.look(&[], &d, 0, 0.0), (false, None));
        // It had begun before: no number that would be a guess.
        x.look(&t(MOVE), &d, 0, 0.0);
        read(8);
        x.look(&t(MOVE), &d, 10, 10.0);
        assert_eq!(x.list().unwrap().percent, None);
        assert!(x.list().unwrap().text.contains("per second"), "{:?}", x.list());
        // Seen from the beginning.
        let mut x = Disks::default();
        x.look(&t("KDE Partition Manager"), &d, 0, 0.0);
        assert!(x.look(&t(MOVE), &d, 5, 5.0).0 && x.busy());
        read(58);
        x.look(&t(MOVE), &d, 505, 505.0);
        let r = x.list().unwrap();
        assert_eq!((r.percent, r.phase, r.task.as_str()), (Some(50), Phase::Running, "Move partition sda5 to the right by 1.00 MiB"));
        assert!(r.text.contains("left"), "{}", r.text);
        let (changed, over) = x.look(&t("100% - All operations successfully finished. — KDE Partition Manager"), &d, 999, 999.0);
        assert!(changed && over.is_some_and(|o| o.0) && !x.busy());
        // It is told once, and gone after an hour.
        assert_eq!(x.look(&t("100% - All operations successfully finished. — KDE Partition Manager"), &d, 1000, 1000.0), (false, None));
        assert_eq!(x.list().unwrap().phase, Phase::Done);
        x.look(&t("KDE Partition Manager"), &d, 9999, 9999.0);
        assert_eq!(x.list(), None);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failure() {
        let mut x = Disks::default();
        let d = Path::new("/nonexistent");
        x.look(&["0% - Shrink partition ‘/dev/sda2’ — KDE Partition Manager".into()], d, 0, 0.0);
        assert_eq!(x.list().unwrap().text, "At work");
        let (_, over) = x.look(&["100% - There were errors while applying operations. Aborted. — KDE Partition Manager".into()], d, 9, 9.0);
        assert_eq!(over.map(|o| o.0), Some(false));
        assert_eq!(x.list().unwrap().phase, Phase::Failed);
    }
}
