//! Reminder store: an append-only event log, replayed at start.
use crate::paths::append;
use crate::timeparse::When;
#[cfg(test)]
use jiff::tz::TimeZone;
use jiff::Zoned;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::{self, Read};
use std::path::PathBuf;

pub use linkagent_core::remind::{pretty, Reminder, MISSED_AFTER};

#[derive(Serialize, Deserialize)]
#[serde(tag = "ev", rename_all = "lowercase")]
enum Event {
    Add(Reminder),
    Due { id: String, due: i64 },
    Gone { id: String, why: String },
}

pub struct Store {
    path: PathBuf,
    pub list: Vec<Reminder>,
    /// Ids that were removed, so a late copy from a phone does not bring one back.
    gone: HashSet<String>,
    /// Grows with every change. Phones keep the list with the highest one.
    pub rev: i64,
}

#[derive(Debug, PartialEq)]
pub struct Fired {
    pub id: String,
    pub text: String,
    pub due: i64,
    pub missed: bool,
    /// Rings aloud until somebody stops it.
    pub ring: bool,
}

#[cfg(test)]
fn zoned(secs: i64) -> Zoned {
    linkagent_core::remind::zoned(secs, &TimeZone::system())
}

fn new_id() -> io::Result<String> {
    let mut b = [0u8; 8];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut b)?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

impl Store {
    pub fn load(path: PathBuf) -> io::Result<Store> {
        let mut list: Vec<Reminder> = Vec::new();
        let mut gone = HashSet::new();
        let rev = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let rev = rev.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        let text = match std::fs::read_to_string(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            r => r?,
        };
        // A power cut can leave half a line at the end; it must not swallow the next event.
        if !text.is_empty() && !text.ends_with('\n') {
            append(&path, "")?;
        }
        let mut lines = 0;
        for line in text.lines() {
            lines += 1;
            match serde_json::from_str(line) {
                Ok(Event::Add(r)) => list.push(r),
                Ok(Event::Due { id, due }) => {
                    if let Some(r) = list.iter_mut().find(|r| r.id == id) {
                        r.due = due;
                    }
                }
                Ok(Event::Gone { id, .. }) => {
                    list.retain(|r| r.id != id);
                    gone.insert(id);
                }
                Err(_) if line.trim().is_empty() => {}
                Err(e) => eprintln!("reminders: skipped a damaged line: {e}"),
            }
        }
        let s = Store { path, list, gone, rev };
        if lines > 1000 + s.list.len() {
            s.compact()?;
        }
        Ok(s)
    }

    fn compact(&self) -> io::Result<()> {
        // Removed ids are forgotten here. By then any late copy from a phone has long expired.
        let tmp = self.path.with_extension("tmp");
        let _ = std::fs::remove_file(&tmp);
        for r in &self.list {
            append(&tmp, &serde_json::to_string(&Event::Add(r.clone()))?)?;
        }
        if self.list.is_empty() {
            append(&tmp, "")?;
        }
        std::fs::rename(tmp, &self.path)
    }

    fn write(&mut self, e: &Event) -> io::Result<()> {
        append(&self.path, &serde_json::to_string(e)?)?;
        let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
        self.rev = ms.max(self.rev + 1);
        Ok(())
    }

    /// Adds a reminder made elsewhere, under its own id. Returns None when there is nothing to add: it is
    /// known, was removed, or its one time is already past (the phone that made it has rung it).
    pub fn insert(&mut self, mut r: Reminder, now: &Zoned) -> io::Result<Option<Reminder>> {
        if self.gone.contains(&r.id) || self.list.iter().any(|x| x.id == r.id) {
            return Ok(None);
        }
        let n = now.timestamp().as_second();
        if r.due < n - MISSED_AFTER {
            match r.after(r.due, now) {
                Some(next) => r.due = next,
                None => return Ok(None),
            }
        }
        self.write(&Event::Add(r.clone()))?;
        self.list.push(r.clone());
        Ok(Some(r))
    }

    /// After a time zone change: repeating reminders keep their wall-clock time in the new zone.
    pub fn retime(&mut self, now: &Zoned) -> io::Result<usize> {
        let n = now.timestamp().as_second();
        let mut moved = Vec::new();
        for r in &mut self.list {
            if let (Some(rule @ crate::timeparse::Rule::Days { .. }), true) = (&r.rule, r.due > n) {
                let due = rule.next(now).timestamp().as_second();
                if due != r.due {
                    r.due = due;
                    moved.push((r.id.clone(), due));
                }
            }
        }
        for (id, due) in &moved {
            self.write(&Event::Due { id: id.clone(), due: *due })?;
        }
        Ok(moved.len())
    }

    pub fn add(&mut self, when: When, text: String, now: &Zoned) -> io::Result<Reminder> {
        let r = Reminder::new(new_id()?, text, when, now);
        self.write(&Event::Add(r.clone()))?;
        self.list.push(r.clone());
        Ok(r)
    }

    /// One that rings aloud until somebody stops it.
    pub fn add_alarm(&mut self, when: When, text: String, now: &Zoned) -> io::Result<Reminder> {
        let r = Reminder { ring: true, ..Reminder::new(new_id()?, text, when, now) };
        self.write(&Event::Add(r.clone()))?;
        self.list.push(r.clone());
        Ok(r)
    }

    pub fn remove(&mut self, id: &str, why: &str) -> io::Result<()> {
        self.write(&Event::Gone { id: id.into(), why: why.into() })?;
        self.list.retain(|r| r.id != id);
        self.gone.insert(id.into());
        Ok(())
    }

    /// `which` is "all", the start of an id, or words from the text.
    pub fn cancel(&mut self, which: &str) -> io::Result<Result<Vec<Reminder>, String>> {
        let which = which.to_lowercase();
        let found: Vec<Reminder> = if which == "all" {
            self.list.clone()
        } else {
            let by_id: Vec<_> = self.list.iter().filter(|r| which.len() >= 4 && r.id.starts_with(&which)).cloned().collect();
            if by_id.is_empty() {
                let has = |r: &&Reminder| {
                    let text = r.text.to_lowercase();
                    let words = |s: &str| {
                        s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>()
                    };
                    let (want, have) = (words(&which), words(&text));
                    !want.is_empty() && want.iter().all(|w| have.contains(w))
                };
                self.list.iter().filter(has).cloned().collect()
            } else {
                by_id
            }
        };
        match found.len() {
            0 => return Ok(Err("No reminder matches that.".into())),
            1 => {}
            _ if which == "all" => {}
            _ => {
                let l: Vec<String> = found.iter().map(|r| format!("  {}  {}", r.short(), r.text)).collect();
                return Ok(Err(format!("More than one matches. Cancel by id:\n{}", l.join("\n"))));
            }
        }
        for r in &found {
            self.remove(&r.id, "cancelled")?;
        }
        Ok(Ok(found))
    }

    /// What rings next, if that is before `until`.
    pub fn next(&self, now: i64, until: i64) -> Option<(String, i64)> {
        self.list.iter().filter(|r| r.due > now && r.due < until).min_by_key(|r| r.due).map(|r| (r.text.clone(), r.due))
    }

    pub fn next_due(&self) -> Option<i64> {
        self.list.iter().map(|r| r.due).min()
    }

    /// Reminders whose time has come. They stay stored until `done` is called.
    pub fn due(&self, now: i64) -> Vec<Fired> {
        let mut v: Vec<Fired> = self
            .list
            .iter()
            .filter(|r| r.due <= now)
            .map(|r| Fired { id: r.id.clone(), text: r.text.clone(), due: r.due, missed: now - r.due > MISSED_AFTER, ring: r.ring })
            .collect();
        v.sort_by_key(|f| f.due);
        v
    }

    /// One-shot reminders go away; recurring ones move on to their next time.
    pub fn done(&mut self, id: &str, now: &Zoned) -> io::Result<()> {
        let Some(r) = self.list.iter_mut().find(|r| r.id == id) else { return Ok(()) };
        let Some(next) = r.after(r.due, now) else { return self.remove(id, "fired") };
        r.due = next;
        self.write(&Event::Due { id: id.into(), due: next })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timeparse::Rule;

    fn now() -> Zoned {
        "2026-12-20T15:30:00[Asia/Kolkata]".parse().unwrap()
    }
    fn plus(secs: i64) -> Zoned {
        now().checked_add(jiff::ToSpan::seconds(secs)).unwrap()
    }
    fn store(name: &str) -> Store {
        let p = std::env::temp_dir().join(format!("linkagent-test-{}-{name}.jsonl", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Store::load(p).unwrap()
    }
    fn reload(s: &Store) -> Store {
        Store::load(s.path.clone()).unwrap()
    }

    #[test]
    fn survives_restart_and_fires_once() {
        let mut s = store("once");
        s.add(When::At(plus(60)), "food".into(), &now()).unwrap();
        let mut s = reload(&s);
        let t = now().timestamp().as_second();
        assert!(s.due(t + 59).is_empty());
        let f = s.due(t + 60);
        assert_eq!((f.len(), f[0].text.as_str(), f[0].missed), (1, "food", false));
        s.done(&f[0].id, &plus(60)).unwrap();
        assert!(s.list.is_empty() && reload(&s).list.is_empty());
    }

    #[test]
    fn same_time_recurring_and_deleted() {
        let mut s = store("three");
        let rule = Rule::Days { mask: 0x7f, hour: 16, minute: 0 };
        s.add(When::At(plus(1800)), "one".into(), &now()).unwrap();
        s.add(When::Every(rule), "two".into(), &now()).unwrap();
        s.add(When::At(plus(1800)), "three".into(), &now()).unwrap();
        s.cancel("three").unwrap().unwrap();
        let at = plus(1800);
        let fired = s.due(at.timestamp().as_second());
        assert_eq!(fired.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), ["one", "two"]);
        for f in &fired {
            s.done(&f.id, &at).unwrap();
        }
        assert!(s.due(at.timestamp().as_second()).is_empty(), "no duplicates");
        let s = reload(&s);
        assert_eq!(s.list.len(), 1);
        assert_eq!(s.list[0].due, plus(1800 + 86400).timestamp().as_second());
    }

    #[test]
    fn missed_recurring_is_reported_once() {
        let mut s = store("missed");
        s.add(When::Every(Rule::Interval { secs: 3600 }), "water".into(), &now()).unwrap();
        let later = plus(10 * 3600 + 120);
        let f = s.due(later.timestamp().as_second());
        assert_eq!((f.len(), f[0].missed), (1, true));
        s.done(&f[0].id, &later).unwrap();
        assert_eq!(s.next_due(), Some(plus(11 * 3600).timestamp().as_second()));
    }

    #[test]
    fn half_written_line_is_ignored() {
        let mut s = store("torn");
        s.add(When::At(plus(60)), "keep".into(), &now()).unwrap();
        let mut text = std::fs::read_to_string(&s.path).unwrap();
        text.push_str("{\"ev\":\"add\",\"id\":\"12");
        std::fs::write(&s.path, text).unwrap();
        let mut s = reload(&s);
        assert_eq!(s.list.len(), 1);
        s.add(When::At(plus(60)), "after".into(), &now()).unwrap();
        assert_eq!(reload(&s).list.len(), 2);
    }

    #[test]
    fn copies_from_phones() {
        let mut s = store("insert");
        let t = now().timestamp().as_second();
        let r = Reminder { id: "p1".into(), text: "tea".into(), due: t + 600, rule: None, ring: false };
        assert!(s.insert(r.clone(), &now()).unwrap().is_some());
        assert!(s.insert(r.clone(), &now()).unwrap().is_none(), "twice");
        s.cancel("tea").unwrap().unwrap();
        assert!(reload(&s).insert(r.clone(), &now()).unwrap().is_none(), "after it was cancelled, even after a restart");
        let old = Reminder { id: "p2".into(), due: t - 3600, ..r.clone() };
        assert!(s.insert(old.clone(), &now()).unwrap().is_none(), "already rung on the phone");
        let daily = Reminder { id: "p3".into(), rule: Some(Rule::Days { mask: 0x7f, hour: 15, minute: 0 }), ..old };
        assert_eq!(s.insert(daily, &now()).unwrap().unwrap().due, plus(23 * 3600 + 1800).timestamp().as_second());
        let before = s.rev;
        s.done("p3", &now()).unwrap();
        assert!(s.rev > before);
    }

    #[test]
    fn time_zone_change() {
        let mut s = store("tz");
        s.add(When::Every(Rule::Days { mask: 0x7f, hour: 16, minute: 0 }), "walk".into(), &now()).unwrap();
        s.add(When::At(plus(3600)), "once".into(), &now()).unwrap();
        let berlin = now().with_time_zone(jiff::tz::TimeZone::get("Europe/Berlin").unwrap());
        assert_eq!(s.retime(&berlin).unwrap(), 1);
        let walk = s.list.iter().find(|r| r.text == "walk").unwrap();
        assert_eq!(zoned(walk.due).with_time_zone(berlin.time_zone().clone()).strftime("%H:%M").to_string(), "16:00");
        assert_eq!(s.list.iter().find(|r| r.text == "once").unwrap().due, plus(3600).timestamp().as_second(), "fixed instant");
        assert_eq!(reload(&s).list, s.list);
    }

    #[test]
    fn cancel_is_careful() {
        let mut s = store("cancel");
        s.add(When::At(plus(60)), "call mum".into(), &now()).unwrap();
        s.add(When::At(plus(60)), "call bank".into(), &now()).unwrap();
        assert!(s.cancel("call").unwrap().is_err());
        assert!(s.cancel("dentist").unwrap().is_err());
        assert!(s.cancel("-").unwrap().is_err());
        s.add(When::At(plus(60)), "follow-up mail".into(), &now()).unwrap();
        assert_eq!(s.cancel("follow-up").unwrap().unwrap().len(), 1);
        assert_eq!(s.cancel("bank").unwrap().unwrap().len(), 1);
        assert_eq!(s.cancel("all").unwrap().unwrap().len(), 1);
    }
}
